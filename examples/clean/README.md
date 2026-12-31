# Cleaning a damaged library

`damaged.bib` holds six classic entries, **damaged artificially** for this example:

- the comma after `publisher` is missing in `ginzburg1969a`;
- `year` is repeated in `isham1981a`;
- the months of the two articles are written `1` and `"January"`;
- empty `note` and `issn` fields were added;
- `year` was moved to the top of `einstein1905a`.

The task is to find the damage, repair it without losing an entry, and normalise the result.

`run.sh` runs everything below on copies in a temporary directory. Set `ZETTEL` to the binary, or have `zettel` on `PATH`. Diagnostics go to standard error; the transcripts show both streams, followed by the exit status.

## The input

```bibtex
% Damaged on purpose: a copy of six classic entries.
@Article{einstein1905a,
  year    = 1905,
  author  = {Einstein, A.},
  title   = {Zur Elektrodynamik bewegter K\"orper},
  doi     = {10.1002/andp.19053221004},
  number  = {10},
  pages   = {891--921},
  volume  = {322},
  adsurl  = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
  journal = {Annalen der Physik},
  month   = 1,
  note    = {},
}

@Article{schroedinger1926a,
  author  = {Schr\"odinger, E.},
  title   = {Quantisierung als Eigenwertproblem},
  doi     = {10.1002/andp.19263840602},
  number  = {6},
  pages   = {489--527},
  volume  = {384},
  adsurl  = {https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S},
  journal = {Annalen der Physik},
  month   = "January",
  issn    = "",
  year    = {1926},
}

@Book{ginzburg1969a,
  author    = {Ginzburg, V. L. and Syrovatskii, S. I.},
  title     = {The origin of cosmic rays},
  publisher = {Pergamon Press}
  adsurl    = {https://ui.adsabs.harvard.edu/abs/1969ocr..book.....G},
  file      = {ginzburg1969a.pdf},
  groups    = {Books},
  year      = {1969},
}

@InProceedings{axford1977a,
  author    = {Axford, W. I. and Leer, E. and Skadron, G.},
  booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
  title     = {The acceleration of cosmic rays by shock waves},
  pages     = {132--137},
  series    = {International Cosmic Ray Conference},
  volume    = {11},
  adsurl    = {http://adsabs.harvard.edu/abs/1977ICRC...11..132A},
  year      = {1977},
}

@PhdThesis{finsler1918a,
  author  = {Finsler, Paul},
  title   = {\"Uber Kurven und Fl\"achen in allgemeinen R\"aumen},
  type    = {Dissertation},
  address = {G\"ottingen, Germany},
  school  = {Universit\"at G\"ottingen},
  year    = {1918},
}

@Proceedings{isham1981a,
  title        = {Quantum gravity 2: a second Oxford symposium},
  editor       = {Isham, C. J. and Penrose, Roger and Sciama, Dennis William},
  isbn         = {9780198519522},
  organization = {Clarendon Press},
  publisher    = {Oxford University Press},
  series       = {Oxford science publications},
  url          = {https://cds.cern.ch/record/99451},
  address      = {Oxford},
  booktitle    = {Quantum gravity 2: a second Oxford symposium},
  lccn         = {lc83174840},
  year = {1981},
  year         = {1981},
}
```

## Find the damage

Reading is strict by default. `--diagnostics json` gives the same report as one JSON object, with stable codes and positions, for scripts. It is a global option.

```text
$ zettel validate damaged.bib
damaged.bib:34:3: error[bibtex.syntax]: expected `,` or the end of the entry
damaged.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
damaged.bib:72:3: error[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
exit 1
```

```text
$ zettel --diagnostics json validate damaged.bib
{"protocolVersion":1,"diagnostics":[{"code":"bibtex.syntax","severity":"error","message":"expected `,` or the end of the entry","location":{"offset":942,"line":34,"column":3}},{"code":"bibtex.lossFreeText","severity":"info","message":"text outside entries is not part of the bibliography","location":{"offset":0,"line":1,"column":1}},{"code":"model.duplicateField","severity":"error","message":"field \"year\" is repeated: the first one is kept","location":{"offset":2289,"line":72,"column":3},"entry":"isham1981a","field":"year"}]}
exit 1
```

## Permissive reading

`--permissive` turns both errors into warnings and carries on, but the file is still reported invalid when a part of it was skipped.

```text
$ zettel validate --permissive damaged.bib
{
  "valid": false
}
damaged.bib:34:3: warning[bibtex.syntax]: expected `,` or the end of the entry
damaged.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
damaged.bib:72:3: warning[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
error[validate.skippedInput]: part of the input was not read (see the warnings): the file is not valid
exit 1
```

**Pitfall:** `ginzburg1969a` is skipped as a whole, not only the text after the missing comma.

## The in-place refusal

Writing that bibliography over its source would delete `ginzburg1969a`, the second `year`, and the comment line, so `--in-place` refuses with exit status 3 and writes nothing.

```text
$ zettel --diagnostics json normalise --permissive --in-place --months abbreviation library.bib
{"protocolVersion":1,"diagnostics":[{"code":"bibtex.syntax","severity":"warning","message":"expected `,` or the end of the entry","location":{"offset":942,"line":34,"column":3}},{"code":"bibtex.lossFreeText","severity":"info","message":"text outside entries is not part of the bibliography","location":{"offset":0,"line":1,"column":1}},{"code":"model.duplicateField","severity":"warning","message":"field \"year\" is repeated: the first one is kept","location":{"offset":2289,"line":72,"column":3},"entry":"isham1981a","field":"year"},{"code":"normalise.month","severity":"info","message":"\"1\" becomes \"jan\"","entry":"einstein1905a","field":"month"},{"code":"normalise.month","severity":"info","message":"\"January\" becomes \"jan\"","entry":"schroedinger1926a","field":"month"},{"code":"convert.inPlaceLoss","severity":"error","message":"nothing is written: --in-place would delete what is not kept (see line 34, 1, 72). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText,bibtex.syntax,model.duplicateField"}]}
exit 3

library.bib is unchanged
```

## Repair, then normalise

The safe route is to repair the two errors by hand (`run.sh` uses `sed`) and then normalise strictly. The `%` comment line at the top is not an entry and would be deleted, so `--in-place` first refuses; `--allow-loss bibtex.lossFreeText` accepts that. Each change is reported.

```text
$ zettel validate library.bib
{
  "valid": true
}
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
exit 0
```

```text
$ zettel normalise --in-place --months abbreviation --field-order --drop-empty --tex-accents library.bib
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
info[normalise.month]: "1" becomes "jan" (entry einstein1905a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry einstein1905a, field note)
info[normalise.fieldOrder]: fields are reordered (entry einstein1905a)
info[normalise.month]: "January" becomes "jan" (entry schroedinger1926a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry schroedinger1926a, field issn)
info[normalise.fieldOrder]: fields are reordered (entry schroedinger1926a)
info[normalise.fieldOrder]: fields are reordered (entry ginzburg1969a)
info[normalise.fieldOrder]: fields are reordered (entry axford1977a)
info[normalise.fieldOrder]: fields are reordered (entry finsler1918a)
info[normalise.fieldOrder]: fields are reordered (entry isham1981a)
error[convert.inPlaceLoss]: nothing is written: --in-place would delete what is not kept (see line 1). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText
exit 3
```

```text
$ zettel normalise --in-place --allow-loss bibtex.lossFreeText --months abbreviation --field-order --drop-empty --tex-accents library.bib
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
info[normalise.month]: "1" becomes "jan" (entry einstein1905a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry einstein1905a, field note)
info[normalise.fieldOrder]: fields are reordered (entry einstein1905a)
info[normalise.month]: "January" becomes "jan" (entry schroedinger1926a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry schroedinger1926a, field issn)
info[normalise.fieldOrder]: fields are reordered (entry schroedinger1926a)
info[normalise.fieldOrder]: fields are reordered (entry ginzburg1969a)
info[normalise.fieldOrder]: fields are reordered (entry axford1977a)
info[normalise.fieldOrder]: fields are reordered (entry finsler1918a)
info[normalise.fieldOrder]: fields are reordered (entry isham1981a)
exit 0
```

```text
$ cat library.bib
@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	journal = {Annalen der Physik},
	year = {1905},
	month = jan,
	volume = {322},
	number = {10},
	pages = {891--921},
	doi = {10.1002/andp.19053221004},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E}
}

@article{schroedinger1926a,
	author = {Schr{\"o}dinger, E.},
	title = {Quantisierung als Eigenwertproblem},
	journal = {Annalen der Physik},
	year = {1926},
	month = jan,
	volume = {384},
	number = {6},
	pages = {489--527},
	doi = {10.1002/andp.19263840602},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S}
}

@book{ginzburg1969a,
	author = {Ginzburg, V. L. and Syrovatskii, S. I.},
	title = {The origin of cosmic rays},
	publisher = {Pergamon Press},
	year = {1969},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1969ocr..book.....G},
	file = {ginzburg1969a.pdf},
	groups = {Books}
}

@inproceedings{axford1977a,
	author = {Axford, W. I. and Leer, E. and Skadron, G.},
	title = {The acceleration of cosmic rays by shock waves},
	booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
	year = {1977},
	volume = {11},
	pages = {132--137},
	adsurl = {http://adsabs.harvard.edu/abs/1977ICRC...11..132A},
	series = {International Cosmic Ray Conference}
}

@phdthesis{finsler1918a,
	author = {Finsler, Paul},
	title = {\"Uber Kurven und Fl{\"a}chen in allgemeinen R{\"a}umen},
	year = {1918},
	type = {Dissertation},
	address = {G{\"o}ttingen, Germany},
	school = {Universit{\"a}t G{\"o}ttingen}
}

@proceedings{isham1981a,
	editor = {Isham, C. J. and Penrose, Roger and Sciama, Dennis William},
	title = {Quantum gravity 2: a second Oxford symposium},
	booktitle = {Quantum gravity 2: a second Oxford symposium},
	publisher = {Oxford University Press},
	year = {1981},
	url = {https://cds.cern.ch/record/99451},
	isbn = {9780198519522},
	organization = {Clarendon Press},
	series = {Oxford science publications},
	address = {Oxford},
	lccn = {lc83174840}
}
```

- `--months` takes `abbreviation` (`jan` to `dec`) or `number` (`01` to `12`).
- `--field-order` uses the order of Zettel.jl 2.x.
- `--drop-empty` removes `note = {}` and `issn = ""`.
- `--tex-accents` writes accented letters as TeX accents.

**Pitfalls:**

- Without `--tex-accents`, `K\"orper` is written back as `Körper`, without a diagnostic. With it, the spelling may still differ from the source (`K{\"o}rper`).
- With `--allow-loss bibtex.lossFreeText` the `%` comment line at the top is gone.
- The whole file is rewritten in the canonical layout. Keep a copy, or use `-o` and compare.

`normalise --journals` is not shown: it replaces journal commands such as `\apj` by journal names, and no such command stands for a journal in these entries.

## Accepting the loss

If the loss is acceptable, name the diagnostic codes in `--allow-loss`. Here `ginzburg1969a` is deleted for good, as the entry count shows.

```text
$ zettel normalise --permissive --in-place --allow-loss bibtex.lossFreeText,bibtex.syntax,model.duplicateField --months number lossy.bib
lossy.bib:34:3: warning[bibtex.syntax]: expected `,` or the end of the entry
lossy.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
lossy.bib:72:3: warning[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
info[normalise.month]: "1" becomes "01" (entry einstein1905a, field month)
info[normalise.month]: "January" becomes "01" (entry schroedinger1926a, field month)
exit 0
```

```text
$ grep -c '^@' damaged.bib lossy.bib
damaged.bib:6
lossy.bib:5
```

`--allow-loss all` accepts every loss; naming the codes is safer. `--in-place` cannot be combined with `-o`.
