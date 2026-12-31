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
A name that must not be split, such as that of an institution, goes inside an extra pair of braces.

### Collaborations

zettel recognises most names of collaborations, and keeps them whole even without the braces.
A name **without a comma** is kept as it is written if one of these holds:

- it has the word *collaboration* or *consortium* (or a plural), as in `CMS Collaboration` or `for the IceCube Collaboration`;
- it ends in *team*, *experiment*, *project*, or *group*, after at least one other word, as in `Planck Team`;
- the whole of it is a collaboration that zettel knows, such as `Telescope Array`, `Fermi-LAT`, or `The Dark Energy Survey`; capitals, hyphens, and a leading "The" do not matter.

The known collaborations are mainly those of high-energy and astroparticle physics, such as `IceCube`, `H.E.S.S.`, `KM3NeT`, or `Daya Bay`; the list is in `crates/zettel-core/src/collaborations.rs`, and it is not complete.

A known name is never matched by its beginning, so that `Virgo Smith` stays a person, and `Pierre Auger` alone is the physicist.
A name with a comma is a person (the exception is a list of collaborations, below), so write `Group, Thomas` for a person whose family name is one of the words above.
Recognition ignores capitals, but the name keeps them exactly as you wrote them: only keys are in lower case.
When you save BibTeX, zettel adds the braces, which BibTeX itself needs.
For any other name that must stay whole, write the braces yourself.
In the fields `collaboration` and `collaborationauthor`, every name without a comma is kept whole.

#### Several collaborations with one noun

`ATLAS, CMS, and LHCb Collaborations` is read as the three names `ATLAS Collaboration`, `CMS Collaboration`, and `LHCb Collaboration`, and a leading "the", "for the", or "on behalf of" is dropped.
The same holds for *Consortia*.
zettel does this only for names that are recognisably collaborations: those of the list above (here also `Pierre Auger`), those that start with "the", and short names in capitals such as `CMS`, `LHCb`, or `D0`.
In the fields `collaboration` and `collaborationauthor`, any single word will do as well, such as `Planck`.
So `John Smith and CMS Collaborations` is left as it is, and so is a name in braces.
Check the result when a name is not one of these: in `author`, `Planck and CMS Collaborations` leaves `Planck` as a person, so write `the Planck and CMS Collaborations`.

#### Collaborations separated by commas

`The LIGO Scientific Collaboration, the Virgo Collaboration, and the KAGRA Collaboration` is read as three names, although BibTeX separates names with `and`.
This happens only if **every** piece between the commas says that it is a collaboration, so that `Family, Given` is always a person.
Wherever two or more collaborations follow one another, each loses a leading "the", "for the", or "on behalf of", so that the three spellings above give the same names.
A collaboration on its own keeps it (`The Virgo Collaboration`), and so does a name in braces.

The fields read as names are `author`, `editor`, `translator`, `collaboration`, `externalauthor`, and `collaborationauthor`.
If you have another such field, tell zettel with the option `--name-field`, followed by the field's name.

Next: [BibTeX, JSON, and YAML](formats.md).
