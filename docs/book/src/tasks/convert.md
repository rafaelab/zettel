# Change the format

LaTeX wants BibTeX, but a program that lists your publications on a web page is far happier with JSON, and YAML is comfortable to read and edit by hand.
Keeping several copies up to date by hand is how they come to disagree.
It is better to keep one file and make the others from it with `zettel convert`.
(What the three formats are is explained in [BibTeX, JSON, and YAML](../ideas/formats.md).)

The examples use `refs.bib`, in the folder `examples/convert` of the source code.
It holds two classic works, plus a shortcut for a journal name that was added for this example.

```sh
cd examples/convert
```

## The command

```sh
zettel convert refs.bib -o refs.json
```

```text
refs.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
```

The new file is `refs.json`, and `refs.bib` is not touched.
The message says that one thing did not come along: the line of explanation above the entries, which JSON has no place for.
The first entry of `refs.json` begins like this:

```json
{
	"key": "einstein1905a",
	"type": "article",
	"fields": {
		"author": [
			{
				"family": "Einstein",
				"given": "A."
			}
		],
		"title": "Zur Elektrodynamik bewegter Körper",
		...
```

Each author is split into a family name and a given name, and `K\"orper` has become `Körper`.
The full layout is described in [the JSON and YAML layouts](../reference/files.md).

## Variations

### Make YAML, or go back to BibTeX

The ending of the file name after `-o` decides the format: `.bib`, `.json`, or `.yaml` (`.yml` works too).

```sh
zettel convert refs.json -o refs.yaml
zettel convert refs.yaml -o again.bib
```

### See the result without saving it

Leave out `-o` and name the format with `--to`.
The result is printed on the screen.

```sh
zettel convert refs.bib --to yaml
```

### Keep accent commands for an older BibTeX

The older `bibtex` program does not handle letters such as `ö` well.
`--tex-accents` writes them as LaTeX commands:

```sh
zettel convert refs.yaml --to bib --tex-accents
```

```bibtex
@string{annphys = "Annalen der Physik"}

@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	...
	journal = annphys,
	month = {01},
	year = {1905}
}
...
```

### Replace shortcuts by their text

In BibTeX, `@string{annphys = "Annalen der Physik"}` defines a shortcut, and `journal = annphys` uses it.
zettel carries shortcuts into JSON and YAML, and back again.
If the program that reads your file does not understand them, write out the full text with `--macros expand`:

```sh
zettel convert refs.bib --to yaml --macros expand
```

### Write files for Zettel.jl 2.x

The Julia package Zettel.jl, in version 2.x, reads a simpler layout.
Ask for it with `--profile zetteljl2`.
That layout cannot hold everything, and zettel then refuses rather than drop something silently.
The file `preamble.bib` in the same folder shows this:

```sh
zettel convert preamble.bib --profile zetteljl2 -o old.json
```

```text
error[convert.lossMacros]: macros are expanded and `strings` is omitted
error[convert.lossPreambles]: Zettel.jl files cannot hold `@preamble`
```

No file is written.
If you accept both losses, name their codes, separated by a comma and no space:

```sh
zettel convert preamble.bib --profile zetteljl2 -o old.json --allow-loss convert.lossMacros,convert.lossPreambles
```

Every loss must be named.
`--allow-loss all` accepts whatever comes, including losses that you did not foresee, so name the codes instead.
[Why zettel sometimes refuses](../ideas/safety.md) says more about this.

## What survives the trip

All fields are kept, including those zettel has no particular use for, such as `adsurl`.
Field names are written in lower case, in all three formats.
Some things are written differently:

- in JSON and YAML, LaTeX notation for characters becomes the character: `--` is stored as `–`, and `\&` as `&`. It is turned back into LaTeX when you return to BibTeX;
- the layout of your BibTeX file does not come back: you get the layout of zettel, as described in [tidy a file](tidy.md#what-rewriting-changes);
- comments and other text outside entries are lost on the way to JSON or YAML. zettel mentions this, but does not stop.

So keep the original file.

## If something goes wrong

| Message | What to do |
|---|---|
| `cannot tell the format of ...` | The name has another ending. Add `--from` for the input or `--to` for the output, followed by `bib`, `json`, or `yaml`. |
| `refusing to overwrite the input` | Give the new file another name. |
| `--in-place keeps the format of the input` | `--in-place` cannot change the format. Use `-o`. |
| `error[convert.loss...]`, and no file | Something does not fit in the format you asked for. Keep the original, or name the codes with `--allow-loss`. |
| `json.syntax: trailing characters` | The file has one entry per line (the "JSON Lines" style), which zettel cannot read. Convert it to one JSON document first. |
| `field "..." is not a name field` | A JSON or YAML file gives a list of people under an unusual field. Add `--name-field` and the name of the field. |

On JSON Lines: zettel accepts the ending `.jsonl`, but reads and writes such a file as ordinary JSON.
It cannot read one entry per line, and what it writes under that name is not in that style either.

With your file in the right format, you may want to [sort, search, and rename keys](organise.md).
