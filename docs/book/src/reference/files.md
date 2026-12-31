# The JSON and YAML layouts

BibTeX is made for LaTeX, and other programs find it awkward.
JSON and YAML are two general-purpose ways of writing data as plain text, which almost every programming language can read.
zettel can keep a bibliography in either.
This page shows how such a file is arranged, which you need only if you edit one by hand or read it with a program of your own.

JSON and YAML hold the **same** information here.
JSON uses braces and quotes, and YAML uses indentation.

There are two arrangements, or **layouts**:

| Layout | When |
|---|---|
| `version1` | the normal one, used unless you say otherwise |
| `zetteljl2` | the one that the Julia package Zettel.jl 2.x reads |

zettel recognises the layout of a file that it reads, so you never have to say which one it is.

## Version 1

Here is a BibTeX file, `preamble.bib` in the folder `examples/convert`, with one abbreviation (`@string`), one piece of LaTeX set-up (`@preamble`), and one article:

```bibtex
@preamble{"\providecommand{\exampleonly}{}"}

@string{annphys = "Annalen der Physik"}

@Article{schroedinger1926a,
  author  = {Schr\"odinger, E.},
  title   = {Quantisierung als Eigenwertproblem},
  doi     = {10.1002/andp.19263840602},
  number  = {6},
  pages   = {489--527},
  volume  = {384},
  adsurl  = {https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S},
  journal = annphys,
  month   = {01},
  year    = {1926},
}
```

### In JSON

```sh
zettel convert preamble.bib -o preamble.json
```

```json
{
	"schemaVersion": 1,
	"strings": [
		{
			"name": "annphys",
			"value": "Annalen der Physik"
		}
	],
	"preambles": [
		"\\providecommand{\\exampleonly}{}"
	],
	"entries": [
		{
			"key": "schroedinger1926a",
			"type": "article",
			"fields": {
				"author": [
					{
						"family": "Schrödinger",
						"given": "E."
					}
				],
				"title": "Quantisierung als Eigenwertproblem",
				"doi": "10.1002/andp.19263840602",
				"number": "6",
				"pages": "489–527",
				"volume": "384",
				"adsurl": "https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S",
				"journal": {
					"concat": [
						{
							"macro": "annphys"
						}
					]
				},
				"month": "01",
				"year": "1926"
			}
		}
	]
}
```

Note that the backslash is written twice, as JSON requires, and that the two hyphens of the pages became a dash (–).
It becomes `--` again in BibTeX.

### In YAML

```sh
zettel convert preamble.bib -o preamble.yaml
```

```yaml
schemaVersion: 1
strings:
- name: "annphys"
  value: "Annalen der Physik"
preambles:
- "\\providecommand{\\exampleonly}{}"
entries:
- key: "schroedinger1926a"
  type: "article"
  fields:
    author:
    - family: "Schrödinger"
      given: "E."
    title: "Quantisierung als Eigenwertproblem"
    doi: "10.1002/andp.19263840602"
    number: "6"
    pages: "489–527"
    volume: "384"
    adsurl: "https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S"
    journal:
      concat:
      - macro: "annphys"
    month: "01"
    year: "1926"
```

### The parts of a file

| Part | What it holds | Needed? |
|---|---|---|
| `schemaVersion` | the number `1`, which says how to read the file | yes |
| `entries` | the list of works | yes |
| `strings` | the `@string` abbreviations, each with a `name` and a `value` | no |
| `preambles` | the text of `@preamble` blocks | no |
| `comments` | the text of `@comment` blocks | no |
| `nameFields` | further fields that hold names of people | no |
| `extensions` | any other data of your own | no |

Each entry has a `key` (the citation key), a `type` (such as `article` or `book`), its `fields`, and, if you wish, its own `extensions`.

Field names are in lower case (`doi`, not `DOI`).
If you give zettel a name with capitals, it writes it in lower case.
All fields are kept, including those that zettel does not know.

### What a field may hold

**Text.** Numbers are written as text too: `"year": "1926"`, with the quotes.
An empty value is `""`.
Accented and special letters are written as the letters themselves (ö). Other TeX, such as mathematics or protective braces, stays in the text as it is.

**Names.** The fields `author`, `editor`, `translator`, `collaboration`, `externalauthor`, and `collaborationauthor` hold a list of names.
Each name takes one of these forms:

| Form | Use it for |
|---|---|
| `{"family": "...", "given": "..."}` | a person; you may add `prefix` (such as "van der") and `suffix` (such as "Jr") |
| `{"literal": "..."}` | an institution or collaboration, whose name must stay whole |
| `{"others": true}` | BibTeX's `and others`; it goes last |

If another field of yours holds names, list it in `nameFields`.
When you convert from BibTeX, the option `--name-field` does this.

**Abbreviations.** `{"concat": [...]}` joins pieces in order.
A piece is either text or `{"macro": "annphys"}`, which stands for the `@string` of that name.
With `--macros expand`, the full text is written instead.

### Extra data: `extensions`

BibTeX has no place for data that are not fields, such as whether you have read a work.
You may add them under `extensions`, preferably grouped under the name of your tool:

```json
"extensions": {
	"myTool": {
		"read": true
	}
}
```

JSON and YAML keep these.
BibTeX cannot, so zettel refuses to drop them unless you say so:

```text
error[convert.lossExtensions]: BibTeX cannot hold `extensions` (entry finsler1918a)
```

### Strictness

zettel rejects a version 1 file with a part that it does not know, so that a misspelling such as `"feilds"` does not pass unnoticed.
With `--permissive`, unknown parts are kept under `extensions` instead, and reported.

The formal description, for programs that check files automatically, is `schemas/zettel-v1.schema.json` in the source code (a "JSON Schema").
It cannot express every rule; `zettel validate` checks the rest.

## The Zettel.jl 2.x layout

Zettel.jl 2.x expects a plain list of entries, with names written as `"Family, Given"`, and it has no place for abbreviations, preambles, comments, or `extensions`.
Ask for it with `--profile zetteljl2`.

Because the file above has an abbreviation and a preamble, zettel first refuses:

```sh
zettel convert preamble.bib --to json --profile zetteljl2
```

```text
error[convert.lossMacros]: macros are expanded and `strings` is omitted
error[convert.lossPreambles]: Zettel.jl files cannot hold `@preamble`
```

You say that the full journal name may replace the abbreviation, and that the preamble may be dropped:

```sh
zettel convert preamble.bib --to json --profile zetteljl2 --macros expand --allow-loss convert.lossPreambles
```

```json
[
	{
		"key": "schroedinger1926a",
		"type": "article",
		"fields": {
			"author": [
				"Schrödinger, E."
			],
			"title": "Quantisierung als Eigenwertproblem",
			"doi": "10.1002/andp.19263840602",
			"number": "6",
			"pages": "489–527",
			"volume": "384",
			"adsurl": "https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S",
			"journal": "Annalen der Physik",
			"month": "01",
			"year": "1926"
		}
	}
]
```

The messages `info[convert.lossMacros]` and `warning[convert.lossPreambles]` then remind you of both changes.
With `--to yaml`, you get the same content in YAML:

```yaml
- key: "schroedinger1926a"
  type: "article"
  fields:
    author:
    - "Schrödinger, E."
    title: "Quantisierung als Eigenwertproblem"
    doi: "10.1002/andp.19263840602"
    number: "6"
    pages: "489–527"
    volume: "384"
    adsurl: "https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S"
    journal: "Annalen der Physik"
    month: "01"
    year: "1926"
```

A repeated key cannot be written in this layout at all.

### Reading older files

zettel also reads files of this kind that were written by hand or by older programs: a list of entries, or a single entry on its own.
Names may be text, and a number such as `1926` is accepted and read as text, with a warning.
A name without a comma is read as given names followed by the family name, which is wrong for an institution, so check the warnings.
(A [collaboration](../ideas/entries.md#collaborations) is recognised and kept whole, and so is any such name in the fields `collaboration` and `collaborationauthor`.)

When you rewrite such a file with `--in-place`, it keeps this layout.
In every other case the result is version 1, unless you add `--profile zetteljl2`.

## Limits to keep in mind

- A file must be written in UTF-8, the usual encoding of text.
- A [`.jsonl` file](../ideas/formats.md#json-lines) holds only entries: no abbreviations, preambles, comments, or `extensions` of the whole file.
- A YAML file may hold one document only, and may not use anchors (`&`), aliases (`*`), merge keys (`<<`), or tags (`!`), apart from `!!str`. An empty value must be `""`, not left blank.
- Comments in YAML (the text after a `#`) are lost when zettel rewrites the file. `--in-place` refuses, unless you add `--allow-loss yaml.lossComment`.
- The layout of the file (spacing and quotes) is not preserved: zettel writes it its own way.
