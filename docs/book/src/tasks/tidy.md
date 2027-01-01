# Tidy a file

A bibliography that has been filled from many sources rarely agrees with itself: months are written as `1`, `"January"`, or `jan`, fields come in any order, and some are empty.
Most of this does no harm until you compare two versions of the file, or a bibliography style prints one month differently from the others.
`zettel normalise` makes the entries uniform, and reports the values it changes.

The examples continue with `library.bib`, the file repaired in [check a file](check.md).

## The command

```sh
zettel normalise library.bib --months abbreviation --drop-empty -o tidy.bib
```

```text
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
info[normalise.month]: "1" becomes "jan" (entry einstein1905a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry einstein1905a, field note)
info[normalise.month]: "January" becomes "jan" (entry schroedinger1926a, field month)
info[normalise.droppedEmpty]: the empty field is removed (entry schroedinger1926a, field issn)
```

Here `--months abbreviation` asks for months as `jan`, `feb`, and so on, `--drop-empty` removes fields that hold nothing, and `-o tidy.bib` saves the result in a new file.
Your own file is not touched.
Without `-o`, the result is printed on the screen instead.

The first entry looked like this:

```bibtex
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
```

In `tidy.bib` it reads:

```bibtex
@article{einstein1905a,
	year = {1905},
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = {Annalen der Physik},
	month = jan
}
```

More has changed than you asked for, and this is explained [below](#what-rewriting-changes).

## Variations

### Put the fields in a fixed order

Add `--field-order` if you want the author, title, journal, and year to be in the same place in every entry.

```sh
zettel normalise library.bib --months abbreviation --drop-empty --field-order -o tidy.bib
```

```bibtex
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
```

The order is the one used by the Julia package Zettel.jl.
Fields that are not in its list come last, in the order they had.

### Write months as numbers

`--months number` gives `01` to `12`.
It reads numbers, English month names, and their first three letters.
Anything else, such as `Jan.` with a full stop, is left as it is, without a message.

### Write out journal names

Astronomy databases often give a journal as a LaTeX command, such as `\apj`, which only works if your LaTeX setup defines it.
With `--journals`, zettel writes the name instead — `\apj` becomes `The Astrophysical Journal`.
It knows the commands used by the AASTeX class and by ADS; other journal names are left alone.

### Accented letters

In BibTeX, zettel writes accented letters as LaTeX commands, which every version of the `bibtex` program understands:

```bibtex
title = {Zur Elektrodynamik bewegter K{\"o}rper},
```

If your file already types them as letters, such as `ö`, zettel keeps them so.
`--tex-accents` and `--utf8` choose one way or the other.

### Change the file itself

With `--in-place` the result replaces your file.
zettel keeps no backup, so make a copy first:

```sh
cp library.bib library-backup.bib
zettel normalise library.bib --months abbreviation --drop-empty --in-place
```

```text
...
error[convert.inPlaceLoss]: nothing is written: --in-place would delete what is not kept (see line 1). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText
```

Nothing has happened yet.
The first line of this file is a comment, and rewriting the file would delete it.
If you do not need the comment, say so:

```sh
zettel normalise library.bib --months abbreviation --drop-empty --in-place --allow-loss bibtex.lossFreeText
```

The messages are the same as before, without the error, and the file is now rewritten.

### Only fix the layout, and keep the comments

If you want a regular layout and nothing else, use `convert` instead.
From BibTeX to BibTeX, it keeps your comments and other text between the entries:

```sh
zettel convert library.bib -o tidy.bib
```

It has no options for months, empty fields, journals, or field order.

## What rewriting changes

Whenever zettel writes a BibTeX file, it writes it from scratch in its own layout.
Only some of the changes are reported, so it is worth knowing the rest.

| In your file | In the result |
|---|---|
| `@Article`, `Author` | entry types and field names in lower case |
| `title = "..."`, `year = 1905` | values in braces |
| your indentation and final commas | one tab before each field, no final comma |
| a value broken over several lines | one line, with single spaces |
| `K\"orper` | `K{\"o}rper` |
| `Albert Einstein` as author or editor | `Einstein, Albert` |
| `@string`, `@preamble`, `@comment` | kept, but `normalise` moves them to the top |
| comments and other text outside entries | **deleted**, except by `convert` from BibTeX to BibTeX |

Citation keys are not changed; for that, see [sort, search, and rename keys](organise.md).
No field is removed unless it is empty and you ask for `--drop-empty`.
To see all the differences, write to a new file with `-o` and compare the two in your editor before you replace anything.

## If something goes wrong

| Message or symptom | What to do |
|---|---|
| messages with `error`, and no result | The file cannot be read. [Check it](check.md) and repair it first. |
| `refusing to overwrite the input` | You gave `-o` the name of the file you are reading. Choose another name, or use `--in-place`. |
| `the argument '--in-place' cannot be used with '--output <PATH>'` | Choose one of the two. |
| `nothing is written: --in-place would delete what is not kept` | Write to a new file with `-o`, or accept the loss as shown above. |
| a month was not changed | It is written in a way that is not recognised. Correct it by hand. |

If you need the same references in another format, continue with [change the format](convert.md).
