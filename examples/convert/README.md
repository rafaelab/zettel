# Converting between BibTeX, JSON, and YAML

`zettel convert` rewrites a bibliography in another format. Without `--to`, the output format follows the extension of the `-o` file, or else that of the input. The entries are classic works; the `@string` macro `annphys` and the `@preamble` were added for this example. `sh run.sh` runs the whole example (set `ZETTEL` if `zettel` is not on your `PATH`); it writes its files to a temporary directory.

The inputs are `refs.bib`:

```bibtex
Classic works; the macro annphys is added for this example.

@string{annphys = "Annalen der Physik"}

@Article{einstein1905a,
  author  = {Einstein, A.},
  title   = {Zur Elektrodynamik bewegter K\"orper},
  doi     = {10.1002/andp.19053221004},
  number  = {10},
  pages   = {891--921},
  volume  = {322},
  adsurl  = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
  journal = annphys,
  month   = {01},
  year    = {1905},
}

@PhdThesis{finsler1918a,
  author  = {Finsler, Paul},
  title   = {\"Uber Kurven und Fl\"achen in allgemeinen R\"aumen},
  type    = {Dissertation},
  address = {G\"ottingen, Germany},
  school  = {Universit\"at G\"ottingen},
  year    = {1918},
}
```

and `preamble.bib`:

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

## BibTeX to BibTeX

```sh
zettel convert refs.bib
```

```bibtex
Classic works; the macro annphys is added for this example.

@string{annphys = "Annalen der Physik"}

@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = annphys,
	month = {01},
	year = {1905}
}

@phdthesis{finsler1918a,
	author = {Finsler, Paul},
	title = {Über Kurven und Flächen in allgemeinen Räumen},
	type = {Dissertation},
	address = {Göttingen, Germany},
	school = {Universität Göttingen},
	year = {1918}
}
```

Free text, comments, and macros are kept, but the layout is normalised (lower-case entry types, tabs, no trailing comma) and TeX accents such as `\"o` become Unicode letters.

## BibTeX to JSON to YAML

```sh
zettel convert refs.bib -o refs.json
zettel convert refs.json -o refs.yaml
cat refs.yaml
```

The first command reports on standard error:

```text
refs.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
```

and `refs.yaml` is:

```yaml
schemaVersion: 1
strings:
- name: "annphys"
  value: "Annalen der Physik"
entries:
- key: "einstein1905a"
  type: "article"
  fields:
    author:
    - family: "Einstein"
      given: "A."
    title: "Zur Elektrodynamik bewegter Körper"
    doi: "10.1002/andp.19053221004"
    number: "10"
    pages: "891–921"
    volume: "322"
    adsurl: "https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E"
    journal:
      concat:
      - macro: "annphys"
    month: "01"
    year: "1905"
- key: "finsler1918a"
  type: "phdthesis"
  fields:
    author:
    - family: "Finsler"
      given: "Paul"
    title: "Über Kurven und Flächen in allgemeinen Räumen"
    type: "Dissertation"
    address: "Göttingen, Germany"
    school: "Universität Göttingen"
    year: "1918"
```

Names are split into parts, and a macro use is stored as `{"macro": ...}`, so it survives the trip back. `refs.json` has the same structure.

## Back to BibTeX, with TeX accents

BibTeX output is UTF-8 by default, which classic 8-bit `bibtex` does not handle well. Use `--tex-accents` for it:

```sh
zettel convert refs.yaml --to bib --tex-accents
```

```bibtex
@string{annphys = "Annalen der Physik"}

@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = annphys,
	month = {01},
	year = {1905}
}

@phdthesis{finsler1918a,
	author = {Finsler, Paul},
	title = {\"Uber Kurven und Fl{\"a}chen in allgemeinen R{\"a}umen},
	type = {Dissertation},
	address = {G{\"o}ttingen, Germany},
	school = {Universit{\"a}t G{\"o}ttingen},
	year = {1918}
}
```

The free text of the original is gone: it was already dropped on the way to JSON.

## `@string` macros and standard input

`--macros keep` is the default. `--macros expand` writes the values in place of the macros. Standard input (`-`) has no extension, so give `--from`:

```sh
zettel convert - --from bib --to bib --macros expand < preamble.bib
```

```bibtex
@preamble{"\providecommand{\exampleonly}{}"}

@article{schroedinger1926a,
	author = {Schrödinger, E.},
	title = {Quantisierung als Eigenwertproblem},
	doi = {10.1002/andp.19263840602},
	number = {6},
	pages = {489--527},
	volume = {384},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1926AnP...384..489S},
	journal = {Annalen der Physik},
	month = {01},
	year = {1926}
}
```

```text
info[convert.lossMacros]: macros are expanded and `strings` is omitted
```

## Profiles and blocked conversions

For JSON and YAML, `--profile version1` (the default) writes the versioned document above; `--profile zetteljl2` writes the bare list that Zettel.jl 2.x reads. The latter cannot hold macros or `@preamble`, so the conversion is refused:

```sh
zettel convert preamble.bib --profile zetteljl2 -o old.json
echo "exit $?"
```

```text
error[convert.lossMacros]: macros are expanded and `strings` is omitted
error[convert.lossPreambles]: Zettel.jl files cannot hold `@preamble`
exit 3
```

No output file is written. Accept the losses by their codes (comma-separated); every code must be listed:

```sh
zettel convert preamble.bib --profile zetteljl2 -o old.json \
	--allow-loss convert.lossMacros,convert.lossPreambles
cat old.json
```

```text
warning[convert.lossMacros]: macros are expanded and `strings` is omitted
warning[convert.lossPreambles]: Zettel.jl files cannot hold `@preamble`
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

If macros are the only problem, `--macros expand` states that you want them expanded, and no `--allow-loss` is needed:

```sh
zettel convert refs.bib --to yaml --profile zetteljl2 --macros expand
```

```yaml
- key: "einstein1905a"
  type: "article"
  fields:
    author:
    - "Einstein, A."
    title: "Zur Elektrodynamik bewegter Körper"
    doi: "10.1002/andp.19053221004"
    number: "10"
    pages: "891–921"
    volume: "322"
    adsurl: "https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E"
    journal: "Annalen der Physik"
    month: "01"
    year: "1905"
- key: "finsler1918a"
  type: "phdthesis"
  fields:
    author:
    - "Finsler, Paul"
    title: "Über Kurven und Flächen in allgemeinen Räumen"
    type: "Dissertation"
    address: "Göttingen, Germany"
    school: "Universität Göttingen"
    year: "1918"
```

## Pitfalls

- `old.json` has lost the preamble and the macro for good. Keep the original file.
- `--allow-loss all` accepts every loss, including ones you did not foresee; naming the codes is safer.
- `month = {01}` is kept as the string `01`; `convert` does not turn it into a month macro.
- A misspelt code is not reported: the conversion just stays blocked.
- Exit status 3 means a blocked conversion, as opposed to 1 (invalid data) or 2 (usage error).
