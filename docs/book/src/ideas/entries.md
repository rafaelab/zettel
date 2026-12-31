# Entries, fields, and keys

zettel's messages speak of entries, types, keys, and fields.
These four words describe everything that a bibliography file is made of, and they are worth two minutes.

## One entry, taken apart

```bibtex
@Book{ginzburg1969a,
  author    = {Ginzburg, V. L. and Syrovatskii, S. I.},
  title     = {The origin of cosmic rays},
  publisher = {Pergamon Press},
  adsurl    = {https://ui.adsabs.harvard.edu/abs/1969ocr..book.....G},
  year      = {1969},
}
```

| Part | In this example | What it is |
|---|---|---|
| entry | the whole block | the record of one work |
| type | `Book` | what kind of work it is |
| key | `ginzburg1969a` | the short name by which you cite it |
| field | `year = {1969}` | one detail: a *name* (`year`) and a *value* (`1969`) |

## Types

The usual types are `article`, `book`, `booklet`, `conference`, `inbook`, `incollection`, `inproceedings`, `manual`, `mastersthesis`, `misc`, `phdthesis`, `proceedings`, `techreport`, and `unpublished`.
Capitals do not matter here: `@Book` and `@book` are the same type, and zettel writes `@book`.
A type of your own is accepted, and `validate` mentions it for information.

## Keys

The key is what you put in `\cite{ginzburg1969a}`, so two entries of one file should not share a key.
A key cannot contain spaces, commas, or braces.

zettel compares keys exactly: `a` and `A` are two different keys.
Since other programs may not agree, it warns you about two keys that differ only in capitals.

Keys that follow no pattern are harmless, but hard to remember.
zettel can [make uniform ones](../tasks/organise.md), from the first author's surname and the year.

## Fields

You may use any field name without spaces, including ones of your own, such as `file` or `groups`.
zettel keeps fields that it does not know.
It writes all field names in lower case, so `YEAR` comes out as `year`.

Each type has fields that a reference list expects.
A book, for instance, needs an author or an editor, a title, a publisher, and a year.
When one is missing, `validate` warns you, but the file still counts as valid:

```sh
zettel validate nopub.bib
```

```text
{
  "valid": true
}
warning[validate.missingField]: required field publisher is absent (entry ginzburg1969a)
```

(Here `nopub.bib` is a file of example entries from which the `publisher` line of this book was deleted.)
A *warning* deserves a look; an *error* means that something is wrong enough to stop.

## Values

A value is normally enclosed in braces `{...}` or quotation marks, and a bare number needs neither.
Inside it, zettel understands the usual LaTeX spellings:

- accents such as `K\"orper` are read as `Körper`;
- the two hyphens of a page range, `891--921`, stand for a dash, and are written back as two hyphens in BibTeX;
- braces *inside* a value, which protect capital letters from being changed by a reference style, are kept.

BibTeX also lets you define a shortcut for a text that recurs.
The line `@string{annphys = "Annalen der Physik"}` defines `annphys`, and an entry then says `journal = annphys`, without braces.
zettel keeps the shortcuts.

## Names of people

Fields such as `author` and `editor` hold a list of names, and zettel reads them as such.
Two rules avoid most surprises.

1. Separate people with the word `and`, not with commas.
2. Write the family name first, then a comma, then the rest: `Sciama, Dennis William`.

The editors of one of the example works are written `Isham, C. J. and Penrose, Roger and Sciama, Dennis William`, which zettel understands as three people, each with a family name and given names.
A name that must not be split, such as that of a collaboration or an institution, goes inside an extra pair of braces.

The fields read as names are `author`, `editor`, `translator`, `collaboration`, `externalauthor`, and `collaborationauthor`.
If you have another such field, tell zettel with the option `--name-field`, followed by the field's name.

Next: [BibTeX, JSON, and YAML](formats.md).
