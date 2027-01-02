# Every command and option

This page is for looking things up.
If you are learning, start with [your first five minutes](../start/first-steps.md) and the task chapters, which go one step at a time.
Here, you find everything that the zettel program can do.

## How to read this page

You type a **command** in a terminal.
It always has this shape:

```text
zettel COMMAND FILE [OPTIONS]
```

- The **command** says what to do, such as `sort` or `merge`.
- The **file** is the bibliography to work on. A few commands take something else, such as a DOI.
- An **option** changes how the command does its job. It begins with `--` (or with `-` for its short form), and some options need a value, as in `--by year`.
- In the descriptions, words in capitals, such as `FILE`, stand for something that you choose. Square brackets mark what you may leave out. You type neither the capitals nor the brackets.

You must always name a command: `zettel refs.bib` alone does not work.

The examples use the small files of classic works in the `examples` folder of the source code.
Each section says which folder it uses.
The results are printed as the program prints them, and `...` marks lines that have been left out.

## I want to...

| I want to... | Command |
|---|---|
| check that a file is all right | [`validate`](#validate) |
| change BibTeX into JSON or YAML, or back | [`convert`](#convert) |
| tidy up months, journal names, and field order | [`normalise`](#normalise) |
| put the entries in order | [`sort`](#sort) |
| find works by a word, an author, or a type | [`search`](#search) |
| see one entry | [`get`](#get) |
| change the citation key of one entry | [`rename`](#rename) |
| take entries out of my library | [`remove`](#remove) |
| join several files | [`merge`](#merge) |
| see which works appear twice | [`duplicates`](#duplicates) |
| remove the repeated ones | [`deduplicate`](#deduplicate) |
| make uniform citation keys | [`keys`](#keys) |
| get an entry from its DOI | [`fetch`](#fetch) |
| add a publication to my library, or complete its entry | [`add`](#add) |
| see what a LaTeX document cites | [`aux`](#aux) |
| write the reference list of a LaTeX document | [`bbl`](#bbl) |
| see which keys a reference list holds | [`bbl-keys`](#bbl-keys) |
| save only the works that a document cites | [`cited`](#cited) |
| get help on the screen | [`help`](#help) |

## Options that many commands share

### Where the result goes

This is the point to understand first, because it decides whether a file of yours changes.

- Without any option, the result is **printed on the screen** and no file changes.
- With `-o new.bib`, the result is saved in the file `new.bib`. If `new.bib` already exists, **it is replaced without a question**. The one exception is the file that you are reading: zettel refuses to write over it this way.
- With `--in-place`, the file that you are reading is **changed**. Keep a copy the first time.

A file is replaced in one step, and only when the whole job succeeded.
If something goes wrong, the old file is still there.

`--in-place` is careful in one more way: if the change would delete something that zettel does not keep, such as notes written between two BibTeX entries, nothing is written, and the message names what you would lose.
See [accepting a loss](messages.md#accepting-a-loss).
Comments in a YAML file (the text after a `#`) are among these.

### Which format is used

zettel knows four formats: BibTeX, JSON, JSON Lines, and YAML.
It reads the format from the end of the file name, ignoring capitals.

| The name ends in | Format |
|---|---|
| `.bib`, `.bibtex` | BibTeX |
| `.json` | JSON |
| `.jsonl` | [JSON Lines](../ideas/formats.md#json-lines), one entry per line |
| `.yaml`, `.yml` | YAML |

For the input, `--from` says the format and takes priority over the name.
For the output, `--to` says the format.
Without `--to`, it is the format of the `-o` file name, and otherwise the format of the input (the first input, for `merge`).
With `--in-place`, the file keeps its format.

You can write `-` in place of a file name.
As an input, `-` means "read what another program sends" (or what you paste), and then you must say the format with `--from`:

```sh
cat refs.bib | zettel convert - --from bib --to yaml
```

As an output (`-o -`), `-` means the screen.

### Options for reading

| Option | What it does | Why you would use it |
|---|---|---|
| `--from FORMAT` | says the format of the input: `bib`, `bibtex`, `json`, `jsonl`, `yaml`, or `yml` | the file name does not tell, or you read with `-` |
| `--permissive` | reads a damaged file as far as possible, and reports everything that it repaired or skipped | the file has errors, and you want what can be saved |
| `--name-field FIELD` | says that the field `FIELD` holds names of people; you may give it several times | you have a field of names other than `author`, `editor`, `translator`, `collaboration`, `externalauthor`, and `collaborationauthor` |

### Options for writing

| Option | What it does | Why you would use it |
|---|---|---|
| `-o FILE`, `--output FILE` | saves the result in `FILE` | to keep the result |
| `--in-place` | changes the input file; needs exactly one input file, and cannot be combined with `-o` | you want to update your library itself |
| `--to FORMAT` | chooses the format of the result: `bib`, `json`, `jsonl`, or `yaml` | to see another format on the screen |
| `--profile NAME` | chooses the layout of JSON and YAML: `version1` (the normal one) or `zetteljl2` (for the Julia package Zettel.jl 2.x). Without it, `--in-place` keeps the layout that the file has. It has no effect on BibTeX | see [the JSON and YAML layouts](files.md) |
| `--macros keep` or `--macros expand` | keeps the `@string` abbreviations of BibTeX (the normal choice), or writes their full text in their place | another program does not understand abbreviations |
| `--tex-accents` | in BibTeX, always writes letters such as ö as TeX commands, such as `{\"o}` | your file types such letters, and your BibTeX program cannot read them |
| `--utf8` | in BibTeX, keeps such letters as they are | your LaTeX setup reads them, and you prefer them |
| `--allow-loss CODES` | accepts that something is lost; `CODES` is one or more message codes separated by commas, or `all` | zettel refused to write, and you agree with the loss |

Without either option, BibTeX output writes ö, ü, and similar letters **as TeX commands**.
The exception is a BibTeX input that types them as letters: they are then kept.

### Which command takes which options

| Command | Reading options | Writing options | `--in-place` |
|---|---|---|---|
| `convert`, `normalise`, `sort`, `merge`, `deduplicate`, `keys` | all | all | yes (`merge`: with one input) |
| `search`, `get`, `cited` | all | all | no, because the other entries would be lost |
| `validate`, `duplicates` | all | none | no |
| `fetch` | none | all | no |
| `add` | none | `--allow-loss` | yes |
| `rename`, `remove` | none | none | yes |
| `bbl` | `--permissive`, `--name-field` | `-o` | no |
| `aux`, `bbl-keys` | none | none | no |

### Messages

Every command also takes `--diagnostics text` (the normal choice) or `--diagnostics json`, which writes the messages in JSON for other programs.
See [messages and exit statuses](messages.md).

## convert

**Why:** different programs want different formats, and a BibTeX file that was edited by many hands benefits from a uniform layout.
`format` is another name for this command.

```text
zettel convert FILE [OPTIONS]
```

It has no options of its own: the [shared options](#options-that-many-commands-share) say what you want.
In `examples/convert`:

```sh
zettel convert refs.bib -o refs.json
```

```text
refs.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
```

The message says that a line of free text at the top of the file is not copied into the JSON file.
Your `refs.bib` is unchanged.

Other uses:

```sh
zettel convert refs.json --to bib                        # JSON to BibTeX, on the screen
zettel convert refs.bib --macros expand --tex-accents    # tidy the layout, with every accent as a command
zettel convert refs.bib --in-place                       # tidy the layout of the file itself
```

From BibTeX to BibTeX, `convert` rewrites the layout of the entries (indentation, lower-case type names, and so on) and **keeps** your comments and the text between entries.
The other commands that write BibTeX, such as `sort`, do not keep the text between entries.

With `--in-place`, a repeated field stops it (`model.duplicateField`), because only the first copy would remain.

## validate

**Why:** a mistake in a bibliography is easier to find now than when a paper is being compiled.

```text
zettel validate FILE [--from FORMAT] [--permissive] [--name-field FIELD]
```

It changes nothing.
It prints a short report, `"valid": true` or `"valid": false`, on the screen, and the problems as messages with their line numbers where they are known.
It looks for, among other things, errors of writing, repeated keys, missing required fields, cross-references to entries that do not exist, unreadable dates, and DOIs, ISBNs, or ISSNs that are not written correctly.
Warnings alone leave the file valid.

In `examples/clean`, which holds a file damaged on purpose:

```sh
zettel validate --permissive damaged.bib
```

```text
{
  "valid": false
}
damaged.bib:34:3: warning[bibtex.syntax]: expected `,` or the end of the entry
damaged.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
damaged.bib:72:3: warning[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
error[validate.skippedInput]: part of the input was not read (see the warnings): the file is not valid
```

Without `--permissive`, a file that cannot be read gives only the messages and no report.

## normalise

**Why:** entries collected from different places spell the same things differently.
Each option tidies one of them, and nothing else is changed in the data.

```text
zettel normalise FILE [--months STYLE] [--journals] [--field-order] [--drop-empty] [OPTIONS]
```

| Option | What it does |
|---|---|
| `--months abbreviation` | writes months as `jan`, `feb`, and so on |
| `--months number` | writes months as `01`, `02`, and so on |
| `--journals` | replaces journal commands from astronomy, such as `\apj`, by the journal's name (here, The Astrophysical Journal) |
| `--field-order` | puts the fields of each entry in the order that Zettel.jl 2.x uses: authors, title, journal, and so on |
| `--drop-empty` | removes fields with nothing in them |

In `examples/query`:

```sh
zettel normalise library.bib --months abbreviation -o tidy.bib
```

```text
info[normalise.month]: "01" becomes "jan" (entry einstein1905a, field month)
info[normalise.month]: "01" becomes "jan" (entry wavemechanics, field month)
```

Every change is reported.
Without any of the four options, the values are not tidied, but the file is still [written afresh](../tasks/tidy.md#what-rewriting-changes): the layout changes, accent commands become letters, and text between entries is left out.

## sort

**Why:** to find your way in a long file, or to list works by year.

```text
zettel sort FILE [--by CRITERION]... [--descending] [OPTIONS]
```

| Option | What it does |
|---|---|
| `--by CRITERION` | what to sort by: `key`, `type`, `year`, `author`, or the name of any field. Give it several times to break ties. Without it, the citation key |
| `--descending` | reverses the order |

In `examples/query`, newest first:

```sh
zettel sort library.bib --by year --descending -o newest.bib
```

The keys in `newest.bib` are then, in order, `oxford2` (1981), `icrc1900a` (1977), `Ginzburg:1969`, `wavemechanics` (1926), `finsler-thesis` (1918), and `einstein1905a` (1905).

```sh
zettel sort library.bib --by author --by year    # by author, then by year
```

Entries that lack the value come last, in either direction.
An entry that others point to with `crossref` is moved after them, as classic BibTeX requires.

## search

**Why:** to pick out some works without reading the whole file.

```text
zettel search FILE [TEXT]... [--field NAME=TEXT]... [--entry-type TYPE] [--exact] [--case-sensitive] [OPTIONS]
```

| Option | What it does |
|---|---|
| `TEXT` | a word that must appear in the key or in some field |
| `--field NAME=TEXT` | a word that must appear in the field `NAME` |
| `--entry-type TYPE` | only entries of this type, such as `book` |
| `--exact` | the whole value, or one whole name, must be equal to your text |
| `--case-sensitive` | capitals and accents must match too |

You need at least one `TEXT`, `--field`, or `--entry-type`.
**All** conditions must be met.
Normally, capitals and accents are ignored, so `schrodinger` finds Schrödinger.
In `examples/query`:

```sh
zettel search library.bib --field author=schrodinger
```

```bibtex
@article{wavemechanics,
	author = {Schr{\"o}dinger, E.},
	title = {Quantisierung als Eigenwertproblem},
...
}
```

```sh
zettel search library.bib annalen quantisierung                  # both words
zettel search library.bib --field 'editor=Roger Penrose' --exact # one whole name
```

Quote a condition that holds spaces.
A name is found both as `Penrose, Roger` and as `Roger Penrose`.
If nothing is found, nothing is printed, and that is not an error.

## get

**Why:** to look at one entry, or to copy it elsewhere.

```text
zettel get FILE (--key KEY | --position N) [OPTIONS]
```

| Option | What it does |
|---|---|
| `--key KEY` | the entry with this citation key; capitals matter |
| `--position N` | the entry at this place in the file, counting from **0** |

Give exactly one of the two.
In `examples/query`:

```sh
zettel get library.bib --key finsler-thesis --tex-accents
```

```bibtex
@phdthesis{finsler-thesis,
	author = {Finsler, Paul},
	title = {{\"U}ber Kurven und Fl{\"a}chen in allgemeinen R{\"a}umen},
	type = {Dissertation},
	address = {G{\"o}ttingen, Germany},
	school = {Universit{\"a}t G{\"o}ttingen},
	year = {1918}
}
```

## merge

**Why:** two libraries, yours and a colleague's, say, have to become one.

```text
zettel merge --policy POLICY FILE... [--prefer SIDE] [--removed FILE] [OPTIONS]
```

The files may be in different formats, and they are joined in the order in which you name them.
An entry that repeats another one exactly is left out.
The difficulty is two **different** entries with the same citation key, and zettel does not guess what you want: you must choose a policy.

| Option | What it does |
|---|---|
| `--policy error` | writes nothing, and names the shared keys |
| `--policy rename` | keeps every entry, and gives the later ones new keys |
| `--policy keep-first` | keeps the first one, and drops the others |
| `--policy keep-last` | keeps the last one, and drops the others |
| `--policy combine` | puts the fields of the entries together in one |
| `--prefer first` or `--prefer last` | for `combine`: which value to keep when two differ |
| `--removed FILE` | saves the entries that were dropped or combined, as JSON; `-` shows them on the screen, which needs `-o` for the result |

`rename` is the policy that loses nothing.
`combine` refuses entries that are clearly different works (for instance, with different DOIs).
In `examples/merge`:

```sh
zettel merge --policy rename mine.bib theirs.bib -o all.bib
```

```text
warning[merge.renamed]: input 2: "andp" is renamed andp_2 (entry andp_2)
warning[merge.renamed]: input 2: "ginzburg1969a" is renamed ginzburg1969b (entry ginzburg1969b)
info[cli.renamed]: citations to "andp" should now use "andp_2" (entry at position 3)
info[cli.renamed]: citations to "ginzburg1969a" should now use "ginzburg1969b" (entry at position 5)
```

If your documents cite a renamed entry, change the key in their `\cite{...}` commands.

Note that `merge` compares **keys** only.
The same work under two different keys stays twice, and that is what the next two commands are for.

## duplicates

**Why:** to see which works appear more than once before you remove anything.

```text
zettel duplicates FILE [--threshold T] [--from FORMAT] [--permissive] [--name-field FIELD]
```

It changes nothing.
It prints groups of entries that look like the same work, with their positions (counting from 0), their keys, and the reason:

| Reason | The entries... |
|---|---|
| `identical` | have the same type and the same fields |
| `doi` | have the same DOI |
| `arxiv` | have the same arXiv identifier |
| `metadata` | have the same year and authors, and very similar titles |

In `examples/merge`, on the file `all.bib` made above:

```sh
zettel duplicates all.bib
```

```text
{
  "groups": [
    {
      "positions": [
        0,
        4
      ],
      "keys": [
        "andp",
        "Einstein:1905"
      ],
      "reasons": [
        "doi"
      ]
    },
...
```

`--threshold T` says how similar two titles must be, from 0 (anything) to 1 (identical).
Without it, `T` is 0.95.
The test is a rule of thumb: read the groups before you act on them.

## deduplicate

**Why:** to remove the repeated works that `duplicates` shows.

```text
zettel deduplicate --policy POLICY FILE [--prefer SIDE] [--threshold T] [--removed FILE] [OPTIONS]
```

| Option | What it does |
|---|---|
| `--policy error` | writes nothing if there are duplicates, and names them |
| `--policy keep-first` | keeps the first entry of each group |
| `--policy keep-last` | keeps the last entry of each group |
| `--policy combine` | puts the fields together, under the first key |
| `--prefer first` or `--prefer last` | for `combine` (ignored by the other policies): which value to keep when two differ |
| `--threshold T` | as for `duplicates` |
| `--removed FILE` | saves the entries that were dropped or combined, as JSON |

```sh
zettel deduplicate --policy combine --prefer first all.bib -o clean.bib --removed removed.json
```

```text
warning[resolve.removed]: entry 4 ("Einstein:1905") is removed in favour of entry 0 ("andp") (entry Einstein:1905)
warning[combine.overridden]: `title` differs between "ginzburg1969a" and "ginzburg1969b": the first value is kept (entry ginzburg1969a)
...
info[cli.renamed]: citations to "Einstein:1905" should now use "andp" (entry at position 4)
...
```

If there is nothing to remove, the `--removed` file is not written, and a message says so.

## keys

**Why:** keys that follow one rule are easy to guess and to remember.

```text
zettel keys FILE [--scope SCOPE] [--position N]... [--forced-key KEY] [--reserved KEY]... [OPTIONS]
```

A uniform key is made of a name, the year, and a letter, such as `einstein1905a`.
The name is the family name of the first author (with particles such as "van der"), in lower case, without accents or spaces; for an entry with a `collaboration` field, or whose first author is a [collaboration](../ideas/entries.md#collaborations), it is a short form of the name of the collaboration, such as `cms` for `The CMS Collaboration`.
An entry without an author gets the name `entry` (editors are not used).
An entry without a year of four digits keeps its key, with a warning.

| Option | What it does |
|---|---|
| `--scope non-conforming` | changes only the keys that do not have this shape (the normal choice) |
| `--scope all` | looks at every entry; a key that already matches its author and year stays |
| `--position N` | changes only the entry at place `N`, counting from 0; may be given several times, and replaces `--scope` |
| `--forced-key KEY` | uses your own key; works for exactly one entry |
| `--reserved KEY` | does not use this key, for instance because another of your files has it; may be given several times |

In `examples/query`:

```sh
zettel keys library.bib -o keyed.bib
```

```text
info[cli.renamed]: citations to "wavemechanics" should now use "schrodinger1926a" (entry at position 1)
info[cli.renamed]: citations to "Ginzburg:1969" should now use "ginzburg1969a" (entry at position 2)
info[cli.renamed]: citations to "finsler-thesis" should now use "finsler1918a" (entry at position 4)
info[cli.renamed]: citations to "oxford2" should now use "entry1981a" (entry at position 5)
```

Note that `icrc1900a` was not changed, because it already has the shape of a uniform key, although it matches neither its author nor its year.
`--scope all` would change it to `axford1977a`.

```sh
zettel keys library.bib --position 5 --forced-key isham:qg2 -o new.bib
```

Remember to change the keys in the `\cite{...}` commands of your documents.

## fetch

**Why:** typing an entry by hand invites mistakes, and the publisher has registered the data already.

```text
zettel fetch DOI [--provider NAME] [OPTIONS]
```

This command uses the internet, as does [`add`](#add); no other does.
A **DOI** is the permanent identifier of a publication, such as `10.1002/andp.19053221004`.
You may also write it as `doi:10.1002/...` or `https://doi.org/10.1002/...`.

| Option | What it does |
|---|---|
| `--provider crossref` | asks Crossref, which registers most journal articles (the normal choice) |
| `--provider datacite` | asks DataCite, which registers data sets and similar items |

```sh
zettel fetch 10.1002/andp.19053221004
```

```bibtex
@article{Einstein1905,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	journal = {Annalen der Physik},
	publisher = {Wiley},
	year = {1905},
	volume = {322},
	number = {10},
	pages = {891-921},
	doi = {10.1002/andp.19053221004},
...
}
```

The result is BibTeX unless `--to` or the name of the `-o` file says otherwise.
The simple fields of the record are kept, with their names in lower case, including some that only the registry uses, such as `score` or `reference-count`; the counts may differ when you try.
The data are as registered, so **read them** before you rely on them.
Note the single hyphen in the pages above.

**Careful:** `-o` replaces the file, so do not give it the name of your library.
To add the work to a library, use [`add`](#add).
You can also save the entry in a new file and then merge (here in `examples/query`):

```sh
zettel fetch 10.1002/andp.19053221004 -o one.bib
zettel merge --policy rename library.bib one.bib -o all.bib
```

The new key is the family name and the year, without a letter, and it is not checked against your library.
It keeps accented letters, as in `Schrödinger1926`, which some LaTeX set-ups do not accept; [`keys`](#keys) replaces it by a uniform key.
The library above already holds this work under `einstein1905a`, so `duplicates` will show the pair.

## add

**Why:** a new publication should enter your library once, under a key that is free, and without disturbing what you wrote there.

```text
zettel add FILE.bib IDENTIFIER [OPTIONS]
```

This command uses the internet.
Without `--in-place`, it only shows what it would change.

| Identifier | Examples | Asks |
|---|---|---|
| DOI | `10.1002/andp.19053221004`, `doi:10.1002/...`, `https://doi.org/10.1002/...` | Crossref |
| arXiv number | `1207.7214`, `arXiv:1207.7214v2`, `hep-th/9711200`, `https://arxiv.org/abs/1207.7214`, `10.48550/arXiv.1207.7214` | arXiv |
| bibcode | `1905AnP...322..891E`, `https://scixplorer.org/abs/1905AnP...322..891E/abstract`, or the older address at `ui.adsabs.harvard.edu` | SciX |

| Option | What it does |
|---|---|
| `--in-place` | makes the changes in the file |
| `--provider NAME` | asks another service: `crossref`, `datacite`, `arxiv`, or `scix`. `datacite` takes DOIs and arXiv numbers; each of the others takes its own kind of identifier |
| `--replace-field FIELD` | takes the service's value of `FIELD` in place of yours; you may give it several times |
| `--key KEY` | updates the entry `KEY`, which you have checked to be the work |
| `--new` | adds a new entry although similar ones are there. It cannot be combined with `--key` |
| `--json` | prints the proposed changes as JSON |
| `--allow-loss CODES` | as for the other commands |

What happens depends on what your library holds:

| Your library | Result |
|---|---|
| has nothing like the work | a new entry at the end, with a key as [`keys`](#keys) makes them, and a letter that is free |
| has one entry with the same identifier, and nothing speaks against it | that entry keeps its key and gets the fields that it lacks. Where a value differs, yours is kept and both are shown |
| has an entry that only looks similar, several entries with the identifier, or one with a conflict | nothing, until you choose with `--key` or `--new` |

A conflict is, for example, another DOI, another version of an arXiv paper, a very different title, or a preprint in your library where the record is of the published article.
While a choice is left to you, a preview ends with exit status 0 and a warning; with `--in-place`, nothing is written and the exit status is 1.

Only the fields that are added or replaced are written: comments, abbreviations, and the layout of the rest stay as they are.
The same command given twice changes nothing the second time, as long as the service gives the same answer.
Only bibliographic fields are taken over, not the abstract or the service's own counts.
`FILE` must be BibTeX without errors of writing; with `-`, it is read from another program, and the changes are only shown.

SciX, the successor of ADS, answers only with the token of a (free) account, which you make at <https://scixplorer.org/user/settings/token>.
zettel reads it from the environment variable `SCIX_TOKEN`, and sends it to SciX only.

In `examples/add`, a work that the library has already:

```sh
zettel add library.bib 10.1002/andp.19053221004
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

With `--json`, the answer has these members:

| Member | Meaning |
|---|---|
| `status` | `new`, `update`, `unchanged`, or `review` (a choice is left to you) |
| `applied` | whether the file was changed |
| `provider`, `identifier` | the service, and the identifier that it was asked for |
| `key` | the entry that is added or updated, or `null` while a choice is left to you |
| `additions`, `replacements`, `differences` | lists of fields, each with `field`, `remote` (the service's value), and `local` (yours, if there is one) |
| `candidates` | the entries that may be the work, each with `key`, `position`, `isExact` (whether an identifier agrees), `evidence`, and `conflicts` |
| `conflicts` | what is doubtful about the record itself, such as another identifier than the one asked for |

See also [the chapter with worked examples](../tasks/add.md).

## rename

**Why:** a key that you did not choose, such as `Einstein1905` from a publisher, may not fit the habits of your library.

```text
zettel rename FILE.bib OLD NEW [--in-place] [--json]
```

The entry with the key `OLD` gets the key `NEW`, and the `crossref` and `xdata` fields that name it change with it.
Without `--in-place`, the change is only shown.
`NEW` must not be the key of another entry, even in other capitals, and must not hold spaces, braces, commas, or `\ % # ~ = " ( )`.
Your `.tex` files are not changed: update their `\cite{...}` commands.
To give every entry a uniform key, use [`keys`](#keys).

## remove

**Why:** to take works out of a library without disturbing the rest of the file.

```text
zettel remove FILE.bib KEY... [--force] [--in-place] [--json]
```

Every `KEY` must name one entry, or nothing is removed.
An entry that another one refers to, as a chapter refers to its book with `crossref`, stays unless you give `--force`, or remove both.
Without `--in-place`, the removal is only shown.
Only the entries themselves go: the comments and blank lines around them stay.

## aux

**Why:** when LaTeX runs, it notes what you cited in a file ending in `.aux`.
This command shows what that file says.

```text
zettel aux FILE.aux
```

It prints, as JSON, the cited keys, the names of the bibliography files, and the style.
Files that the `.aux` file includes are read too, if they are next to it.
In `examples/latex`:

```sh
zettel aux paper.aux
```

```text
{
  "aux": {
    "bibdata": [
      "refs"
    ],
    "biblatex": false,
    "bibstyle": "unsrt",
    "citations": [
      "schroedinger1926a",
      "einstein1905a",
...
```

## bbl

**Why:** LaTeX takes the reference list of a document from a file ending in `.bbl`.
Usually the program BibTeX writes it; `zettel bbl` can write it instead, also from a JSON or YAML library.

```text
zettel bbl FILE.aux [--style STYLE] [-o FILE] [--permissive] [--name-field FIELD]
```

| Option | What it does |
|---|---|
| `--style STYLE` | `abntex2-alpha`, `abntex2-num`, `alpha`, `full`, `ieeestr`, `jhep`, `plain`, `revtex`, `unsrt`, or `auto`. Without it (or with `auto`), the style that your document names, and `plain` if it names none |
| `-o FILE` | where to write; without it, the `.bbl` file next to the `.aux` file, **which is replaced**; `-o -` shows it on the screen |

```sh
zettel bbl paper.aux
```

```text
warning[bbl.absent]: no entry has this key (entry nobody1900a)
```

The file `paper.bbl` now holds the reference list; the entry that the library lacks is listed as absent.

**Which library is read:** for `\bibliography{refs}`, zettel looks next to the `.aux` file for `refs.json`, `refs.yaml`, `refs.yml`, and `refs.bib`, **in this order**, and reads the first that exists.
If an old `refs.json` sits next to your up-to-date `refs.bib`, the old one is used.

**Limitations:** the styles are those of Zettel.jl, not copies of the BibTeX styles of the same name, so compare the result with what you expect.
In the plain styles, a name that ends in an initial is followed by a second full stop (`Einstein, A..`).
A style that is not in the list, such as `apsrev4-2`, gives an error; choose one with `--style`.
Documents that use the `biblatex` package are not supported.

## bbl-keys

**Why:** to see, or to hand to another program, the keys in a reference list.

```text
zettel bbl-keys FILE.bbl
```

```sh
zettel bbl-keys paper.bbl
```

```text
{
  "keys": [
    "schroedinger1926a",
    "einstein1905a",
...
```

## cited

**Why:** to send a co-author or a journal only the works that your document cites.

```text
zettel cited FILE.bbl LIBRARY [OPTIONS]
```

The entries are written in the order of the reference list.
A cited key that the library lacks gives a warning.

```sh
zettel cited paper.bbl refs.bib -o used.bib
```

```text
warning[cli.absent]: the cited key "nobody1900a" is in no library
```

## help

Each command explains itself on the screen.

```sh
zettel --help          # the list of commands and exit statuses
zettel help sort       # the options of one command
zettel sort --help     # the same
zettel --version       # which version you have
```
