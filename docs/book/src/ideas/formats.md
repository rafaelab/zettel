# BibTeX, JSON, and YAML

The same list of works can be written down in different ways, and each way is called a *format*.
zettel reads and writes three of them.

| Format | File names end in | Choose it when |
|---|---|---|
| BibTeX | `.bib` | you write with LaTeX. If in doubt, choose this one |
| JSON | `.json` | a program of yours, or a web service, has to read the list |
| YAML | `.yaml`, `.yml` | you want to read or edit a structured list by eye |

If you have no reason to use JSON or YAML, you can do everything with `.bib` files.

## One entry, three ways

In BibTeX:

```bibtex
@Article{wavemechanics,
  author  = {Schr\"odinger, E.},
  title   = {Quantisierung als Eigenwertproblem},
  doi     = {10.1002/andp.19263840602},
  number  = {6},
  pages   = {489--527},
  volume  = {384},
  adsurl  = {https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S},
  journal = {Annalen der Physik},
  month   = {01},
  year    = {1926},
}
```

To see it as YAML, ask for the entry and add `--to yaml`:

```sh
zettel get library.bib --key wavemechanics --to yaml
```

```yaml
schemaVersion: 1
entries:
- key: "wavemechanics"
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
    journal: "Annalen der Physik"
    month: "01"
    year: "1926"
```

The file `library.bib` is in the folder `examples/query` of the source code; copy it to your practice folder to try this.
JSON holds the same information as YAML, with braces and brackets in place of indentation:

```json
{
	"schemaVersion": 1,
	"entries": [
		{
			"key": "wavemechanics",
			"type": "article",
			"fields": {
				"author": [
					{
						"family": "Schrödinger",
						"given": "E."
					}
				],
				"title": "Quantisierung als Eigenwertproblem",
...
```

In JSON and YAML each author is split into parts, and `schemaVersion` records the version of the layout.
The full description is in [The JSON and YAML layouts](../reference/files.md).

## How zettel knows the format

It goes by the end of the file name.
To convert, give the new file the ending you want:

```sh
zettel convert library.bib -o library.json
```

[Change the format](../tasks/convert.md) covers the variations, including files with unusual names.

## JSON Lines

A file ending in `.jsonl` holds one entry per line, each written as a JSON object (the "JSON Lines" style):

```text
{"key":"a","type":"misc","fields":{"title":"A"}}
{"key":"b","type":"misc","fields":{"title":"B"}}
```

This is convenient for programs that read a file line by line, and a change to one entry shows up as a change to one line.
A line has no room for what belongs to the whole file, so `@string` shortcuts are written out in full, and `@preamble` and `@comment` blocks cannot be written; zettel stops and asks before it loses either.
zettel also reads a `.jsonl` file that holds one ordinary JSON document, as Zettel.jl writes it; if it rewrites such a file, the result is one entry per line.

## What a change of format keeps

Entries, keys, fields, and `@string` shortcuts survive the journey between BibTeX, JSON, and YAML.
A `.bib` file can hold a few other things:

| In a `.bib` file | What happens to it |
|---|---|
| `@string` shortcuts | kept in all three formats |
| `@preamble` (LaTeX code carried by the file) and `@comment` blocks | kept in all three formats |
| loose text between entries, such as a line beginning with `%` | kept by `convert` from BibTeX to BibTeX; otherwise left out, with a message |
| the alignment of your lines | not kept: zettel writes its own layout |

Comments in YAML files, the text after a `#`, are *not* kept. zettel mentions this, and `--in-place` refuses to delete them unless you say so with `--allow-loss yaml.lossComment`.

## Accented letters

In JSON and YAML, zettel writes accented letters as they are, such as `Körper`.
Mathematics, such as `$\alpha$`, is kept as written in every format.

In BibTeX, it writes LaTeX commands, such as `K{\"o}rper`, because the classic BibTeX program was not written for letters such as `ö` and may mishandle them.
There is one exception: if a BibTeX file that zettel reads already types such letters, its BibTeX output keeps them.
Two options overrule this:

```sh
zettel get refs.bib --key andp --utf8
```

```text
@article{andp,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
...
```

and `--tex-accents`, which writes the commands whatever the file does.
(This `refs.bib` is the practice file of [Your first five minutes](../start/first-steps.md).)

A few letters have no LaTeX command, such as Greek letters outside mathematics.
They stay as they are, and zettel says so.

## Writing JSON and YAML by hand

- In JSON, put numbers in quotation marks, like any other text. `"year": 1905` is refused, with the message that the value must be a string (that is, text).
- zettel refuses names that it does not expect in the layout, so that a misspelling does not pass unnoticed.
- YAML's shortcuts for repeating a value, called *anchors*, are not accepted.

## Files of Zettel.jl

The Julia package Zettel.jl 2.x uses an older layout of JSON and YAML.
zettel reads it without being told, and writes it when you add `--profile zetteljl2`.
Some things do not fit into that layout, and [zettel then refuses](safety.md) rather than drop them.

Next: [Why zettel sometimes refuses](safety.md).
