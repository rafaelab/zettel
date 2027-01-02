# Add a publication to your library

`zettel add` takes the name of a publication, gets its record from the internet, and puts it in your `.bib` file.
If the work is there already, it completes your entry instead of adding a second one.

The outputs below come from `examples/add`, and were recorded from Crossref when the example was written.
The records may have changed since.

## Look first

The library, `refs.bib`, holds Einstein's 1905 paper and a book.
Schrödinger's 1926 paper is not there:

```sh
zettel add refs.bib 10.1002/andp.19263840602
```

```text
New entry schrodinger1926a: 10.1002/andp.19263840602 from crossref

Fields
  + author = Schrödinger, E.
  + title = Quantisierung als Eigenwertproblem
  + journal = Annalen der Physik
  + publisher = Wiley
  + year = 1926
  + volume = 384
  + number = 6
  + pages = 489-527
  + doi = 10.1002/andp.19263840602
  + url = https://doi.org/10.1002/andp.19263840602
  + issn = 0003-3804, 1521-3889

Nothing was written: add --in-place to make these changes.
```

Nothing is written yet.
The key follows the rules of [`zettel keys`](organise.md), with a letter that your library does not use yet.

You may name a publication in other ways too: see [preprints](#preprints-from-arxiv) and [bibcodes](#bibcodes-from-scix) below.

## Then add it

The same command with `--in-place` makes the change:

```sh
zettel add refs.bib 10.1002/andp.19263840602 --in-place
```

The entry is now at the end of the file, and the rest of the file is as it was.

## Complete an entry that you have

Your entry of Einstein's paper lacks some fields, and its volume is the one of the series, 17:

```sh
zettel add refs.bib 10.1002/andp.19053221004
```

```text
Update of einstein1905a: 10.1002/andp.19053221004 from crossref
  Einstein, 1905, Zur Elektrodynamik bewegter Körper

Why einstein1905a
  for      doi: the same: 10.1002/andp.19053221004
  for      title: the same, or nearly
  for      authors: the same
  for      year: the same
  for      pages: the same

Additions (your entry lacks them)
  + publisher = Wiley
  + number = 10
  + url = https://doi.org/10.1002/andp.19053221004
  + issn = 0003-3804, 1521-3889

Differences (your value is kept, unless you give --replace-field FIELD)
  volume
    library   17
    crossref  322

Nothing was written: add --in-place to make these changes.
```

zettel recognised the paper by its DOI, although your file writes it as a web address.
It will add what is missing.
Where the two disagree, it keeps your value and shows you both.
If you prefer that of Crossref, say so for each field:

```sh
zettel add refs.bib 10.1002/andp.19053221004 --replace-field volume --in-place
```

These are the only lines that change:

```diff
10c10
<   volume  = {17},
---
>   volume  = {322},
11a12,15
>   publisher = {Wiley},
>   number = {10},
>   url = {https://doi.org/10.1002/andp.19053221004},
>   issn = {0003-3804, 1521-3889},
```

Your key, your comments, and the abbreviation `adp` are untouched.
If you give the command again, it says `Nothing to change in einstein1905a`.

## When zettel asks you to choose

Sometimes an entry only looks like the work: the title and the author agree, but no identifier does.
Or an identifier agrees, but something else speaks against it, for instance when you have the preprint and the record is of the published article.
zettel then lists the entries, with what speaks for and against each, and writes nothing until you choose:

- `--key KEY` updates the entry `KEY`;
- `--new` adds another entry.

Look at the preview again with your choice, and then add `--in-place`.

## Preprints from arXiv

A *preprint* is a paper that its authors put online, often before a journal prints it.
arXiv numbers them in two ways: `1207.7214` since April 2007, and `hep-th/9711200` before.
zettel takes either, bare, after `arXiv:`, or as the address of the page.
The outputs here come from `examples/arxiv`, which starts with an empty file.

### 1. Look

```sh
zettel add refs.bib hep-th/9711200
```

```text
New entry maldacena1997a: hep-th/9711200 from arxiv

Fields
  + author = Maldacena, Juan M.
  + title = The Large N Limit of Superconformal Field Theories and Supergravity
  + year = 1997
  + doi = 10.1023/A:1026654312961
  + eprint = hep-th/9711200
  + archiveprefix = arXiv
  + primaryclass = hep-th

Nothing was written: add --in-place to make these changes.
```

The key, `maldacena1997a`, is made from the author and the year.
`eprint`, `archiveprefix`, and `primaryclass` are what LaTeX styles use to print the arXiv number.
A trailing `v2` on the number asks for the second version of a paper; without it you get the latest, and your file records no version.

zettel also prints notes that start with `info[provider.`, which are left out above.
Here they say that the names were split into family and given names by rule, and that the journal reference, which arXiv gives as one line of text, was not imported.

### 2. Add it

```sh
zettel add refs.bib https://arxiv.org/abs/hep-th/9711200 --in-place
```

You may name the same paper by its address; asking again later, in any form, changes nothing.

### 3. Follow it into the journal

The record above holds a DOI, because the paper has since been published.
Give that DOI, and the *same* entry is completed, with no second entry:

```sh
zettel add refs.bib 10.1023/A:1026654312961 --in-place
```

```text
Update of maldacena1997a: 10.1023/a:1026654312961 from crossref
  Maldacena, 1999, The Large-N Limit of Superconformal Field Theories and Supergravity

Why maldacena1997a
  for      doi: the same: 10.1023/a:1026654312961
  for      title: the same, or nearly
  for      authors: the same

Additions (your entry lacks them)
  + journal = International Journal of Theoretical Physics
  + publisher = Springer Science and Business Media LLC
  + volume = 38
  + number = 4
  + pages = 1113-1133
  + url = https://doi.org/10.1023/a:1026654312961
  + issn = 0020-7748, 1572-9575

Differences (your value is kept, unless you give --replace-field FIELD)
  author
    library   Maldacena, Juan M.
    crossref  Maldacena, Juan
  title
    library   The Large N Limit of Superconformal Field Theories and Supergravity
    crossref  The Large-N Limit of Superconformal Field Theories and Supergravity
  year
    library   1997
    crossref  1999

The file was changed.
```

Read the differences.
The year 1997 is that of the preprint, and 1999 that of the journal: both are true, and only you know which you mean to cite.
To take the journal's, add `--replace-field year`.
zettel leaves the type of the entry as `misc`, and tells you so; change it to `article` by hand.

## Bibcodes from SciX

[SciX](https://scixplorer.org) (Science Explorer) is the successor of ADS, the database of astronomy and physics.
Its *bibcode* is a name of 19 characters that you can partly read: `1905AnP...322..891E` is the year, the journal (*Annalen der Physik*), the volume, the first page, and the first letter of the author's family name.

### 1. Get a token

SciX answers only to people with a free account.
Make a token at <https://scixplorer.org/user/settings/token>, and put it in the environment variable `SCIX_TOKEN`, for the current terminal:

```sh
export SCIX_TOKEN="paste-your-token-here"
```

A token is a password: keep it out of files that you share.
zettel reads the variable, and does not read files such as `.env` by itself.

### 2. Compare before you change

```sh
zettel add refs.bib 1905AnP...322..891E
```

```text
Update of einstein1905a: 1905AnP...322..891E from scix
  Einstein, 1905, Zur Elektrodynamik bewegter Körper

Why einstein1905a
  for      doi: the same: 10.1002/andp.19053221004
  for      title: the same, or nearly
  for      authors: the same
  for      year: the same
  for      pages: the same

Additions (your entry lacks them)
  + number = 10
  + issn = 0003-3804
  + adsurl = https://scixplorer.org/abs/1905AnP...322..891E/abstract

Differences (your value is kept, unless you give --replace-field FIELD)
  volume
    library  17
    scix     322
  pages
    library  891–921
    scix     891

Nothing was written: add --in-place to make these changes.
```

The library's volume, 17, is that of the series, and SciX has 322.
SciX gives only the first page, while your file has the whole range.
So take the one and keep the other, by naming just the field that you want:

```sh
zettel add refs.bib 1905AnP...322..891E --replace-field volume --in-place
```

### 3. Add a paper by the address of its page

```sh
zettel add refs.bib 'https://scixplorer.org/abs/1926AnP...384..489S/abstract' --in-place
```

Quote such addresses: a bibcode with `&`, as those of *Astronomy & Astrophysics*, would otherwise be misread by the terminal.
Older addresses at `ui.adsabs.harvard.edu` work too, and the `adsurl` field that your library may already have is recognised.

## What is sent

The identifier goes to one outside service: Crossref for a DOI, arXiv for an arXiv number, and SciX for a bibcode.
The name and version of zettel go with it, but no e-mail address and nothing of your files.
The token in `SCIX_TOKEN` is sent to SciX only.

arXiv asks its users to wait three seconds between requests, which matters if you call zettel from a script.

All options are in [the reference](../reference/commands.md#add).

Next: [use zettel with LaTeX](latex.md).
