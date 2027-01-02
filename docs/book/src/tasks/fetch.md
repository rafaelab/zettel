# Get an entry from a DOI

Typing an entry by hand is slow, and it invites mistakes.
Most publications have a *DOI* (digital object identifier), a permanent name such as `10.1002/andp.19263840602`.
With it, `zettel fetch` can ask for the record and write the entry for you.

## Before you start

This command needs the internet, as does [`zettel add`](add.md); no other does.
It sends the DOI to an outside service: Crossref (the default) or DataCite, two organisations that register DOIs.
It also sends the name and version of zettel, but no e-mail address, no other personal data, and none of your files.
As with any request on the web, the service can see your network address.

The outputs below were recorded from Crossref when the example in `examples/fetch` was written.
The records may have changed since.

## Fetch one entry

```sh
zettel fetch 10.1002/andp.19263840602
```

```bibtex
@article{Schrödinger1926,
	author = {Schr{\"o}dinger, E.},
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
...
}
```

The entry appears on the screen, and no file is touched.
You may also paste the DOI as `doi:10.1002/...` or as `https://doi.org/10.1002/...`.
If a DOI contains characters such as parentheses, `;`, or `<`, put quotes around it, or the terminal will misread it.

To save the entry, name a file with `-o`.
The ending chooses the format: `.bib`, `.json`, or `.yaml`.

```sh
zettel fetch 10.1002/andp.19263840602 -o schroedinger.bib
```

**`-o` replaces the file; it does not add to it.**
Never give it the name of your library.

## What is kept

Every simple item of the record becomes a field, with its name in lower case: text, numbers, and lists of these, joined with commas.
Items with an inner structure are left out, without a message.

Some of the fields that you will see are the service's own bookkeeping, such as `score`, `member`, or `is-referenced-by-count` (how often the work has been cited, a number that changes with time).
BibTeX styles normally ignore fields that they do not know.

The key is made from the first author's family name and the year.
It is not compared with the keys that you already have.

## What to check

A record is only as good as what the publisher deposited.
Compare it with the paper before you rely on it, and look for the following.

| Item | What you may find |
| --- | --- |
| `pages` | One hyphen, `489-527`, where BibTeX expects `489--527` |
| `month` | Often absent |
| `journal` | The full name, or a form that differs from the one you use |
| `title` | Capitals that your style may change; sometimes web mark-up |
| key | Non-English letters, as in `Schrödinger1926`, which some BibTeX tools may not accept |

For a key in plain letters, run [`zettel keys`](organise.md) on the fetched file, which turns `Schrödinger1926` into `schrodinger1926a`.

A line starting with `warning[provider.` also asks for your attention: it says that something is missing from the record, or looks odd.

## Add the entry to your library

The short way is [`zettel add`](add.md), which also notices that you have a work already.
The steps below do the same by hand, and work with JSON and YAML libraries too.

The example library, `library.bib`, already holds Einstein's 1905 paper under the key `einstein1905a`.
Suppose that you fetch that paper again, together with Schrödinger's:

```sh
zettel fetch 10.1002/andp.19053221004 -o einstein.bib
zettel fetch 10.1002/andp.19263840602 -o schroedinger.bib
zettel merge --policy error library.bib einstein.bib schroedinger.bib -o merged.bib
```

`merge` succeeds without a word, although Einstein's paper is now there twice: it compares keys, and `einstein1905a` is not `Einstein1905`.
Therefore, look for duplicates after adding fetched entries:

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

If you want your own entry exactly as it was, use `--policy keep-first`.
If you also want the fields that only the new record has, use `combine`:

```sh
zettel deduplicate --policy combine --prefer first merged.bib -o clean.bib
```

```text
warning[combine.overridden]: `pages` differs between "einstein1905a" and "Einstein1905": the first value is kept (entry einstein1905a)
warning[resolve.removed]: entry 3 ("Einstein1905") is removed in favour of entry 0 ("einstein1905a") (entry Einstein1905)
info[cli.renamed]: citations to "Einstein1905" should now use "einstein1905a" (entry at position 3)
```

`--prefer first` keeps your values wherever the two disagree, here the page range.
Look at `clean.bib`, and only then put it in the place of `library.bib`.
The rules are explained in [merge files and remove duplicates](merge.md).

## Ask DataCite instead

DataCite registers, among other things, many data sets and pieces of software.

```sh
zettel fetch --provider datacite 10.1002/andp.19263840602
```

```text
error[provider.status]: the request failed with HTTP status 404
```

The answer 404 means "not found": this DOI is registered with Crossref, not with DataCite.
The examples contain no DOI of DataCite, so no successful answer from it is shown here.

## If something goes wrong

| Message | Meaning and remedy |
| --- | --- |
| `error[provider.invalidDoi]` | What you typed is not a DOI: it starts with `10.` and contains a `/` |
| `error[provider.status] ... 404` | The service does not know this DOI: check it, or try the other service |
| `error[provider.status]` with another number | The service refused or is in trouble: try again later |
| `error[provider.transport]` | No answer arrived: check your internet connection |
| `error[merge.conflict]` | A new entry has the key of an old one: see [the policies](merge.md#choose-another-policy) |

The last one can happen when you fetch a work that you fetched before: its citation count may have changed in the meantime, so that the two entries are no longer identical.

Next: [add a publication to your library](add.md).
