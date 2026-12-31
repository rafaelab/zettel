# Using the `zettel` program

`zettel` works on bibliographies: lists of papers, books, and other works.
It reads and writes three formats: BibTeX (`.bib`), JSON (`.json`), and YAML (`.yaml`).
You type a command in a terminal, and `zettel` does one job.

## Before you start

Install it once, from the folder of the source code:

```sh
cargo install --path crates/zettel-cli
```

This puts `zettel` in `~/.cargo/bin`.
If the terminal says `command not found`, add that folder to your `PATH`:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
```

## How a command looks

```sh
zettel COMMAND FILE [OPTIONS]
```

For example, `zettel sort refs.bib --by year` means: take `refs.bib`, and sort it by year.
You always have to name a command: `zettel refs.bib` alone does not work.

Three things to remember:

1. **Your file is safe.** The result is printed on the screen, and your file is not touched.
2. To save the result in a new file, add `-o new.bib`.
3. To change the file itself, add `--in-place`. Keep a backup the first time.

Use `-` instead of a file name to read from another program, and then say which format it is, with `--from bib`, `--from json`, or `--from yaml`.

Each command explains itself: `zettel sort --help`.

## I want to...

| I want to... | Command |
|---|---|
| check that a file is all right | `zettel validate refs.bib` |
| change the format | `zettel convert refs.bib -o refs.json` |
| tidy it up | `zettel normalise refs.bib -o tidy.bib` |
| put the entries in order | `zettel sort refs.bib --by year` |
| find a work | `zettel search refs.bib Einstein` |
| see one entry | `zettel get refs.bib --key einstein1905a` |
| join two files | `zettel merge --policy rename mine.bib theirs.bib -o all.bib` |
| find works that appear twice | `zettel duplicates refs.bib` |
| remove them | `zettel deduplicate --policy keep-first refs.bib -o clean.bib` |
| make uniform citation keys | `zettel keys refs.bib -o new.bib` |
| get an entry from its DOI | `zettel fetch 10.1002/andp.19053221004` |
| use it with LaTeX | `zettel bbl paper.aux` |

## The commands, one by one

### `validate`: is my file all right?

```sh
zettel validate refs.bib
```

It prints `"valid": true` or `"valid": false`, and lists the problems with their line numbers.
It changes nothing.

### `convert`: change the format

```sh
zettel convert refs.bib -o refs.json
zettel convert refs.json -o refs.yaml
zettel convert refs.bib --to yaml
```

The format follows the end of the file name, or what you say with `--to`.
`format` is another name for this command.
A file ending in `.jsonl` is read and written as ordinary JSON, not as one object per line.

### `normalise`: tidy up

Choose what to tidy. Without any of these options, only the layout of the file changes.

| Option | What it does |
|---|---|
| `--months abbreviation` | writes months as `jan`, `feb`, and so on |
| `--months number` | writes months as `01`, `02`, and so on |
| `--journals` | replaces journal commands, such as `\apj`, by the journal's name |
| `--field-order` | puts the fields of each entry in a fixed order |
| `--drop-empty` | removes fields with nothing in them |

```sh
zettel normalise refs.bib --months abbreviation --drop-empty -o tidy.bib
```

### `sort`: put entries in order

```sh
zettel sort refs.bib                                  # by citation key
zettel sort refs.bib --by year --descending           # newest first
zettel sort refs.bib --by author --by year            # by author, then year
```

`--by` takes `key`, `type`, `year`, `author`, or the name of any field.

### `search`: find works

```sh
zettel search refs.bib cosmic rays                    # both words, anywhere
zettel search refs.bib --field author=Einstein        # in one field
zettel search refs.bib --entry-type book              # only books
```

All conditions must be met.
Capitals and accents are ignored, unless you add `--case-sensitive`.
With `--exact`, the whole value, or one whole name, must be equal to your text.

### `get`: one entry

```sh
zettel get refs.bib --key einstein1905a
zettel get refs.bib --position 0                      # the first entry
```

### `merge`: join files

```sh
zettel merge --policy rename mine.bib theirs.bib -o all.bib
```

Two entries may have the same citation key.
You must say what to do then, with `--policy`:

| Policy | What happens |
|---|---|
| `error` | nothing is written, and you are told the keys |
| `rename` | both are kept, and the second gets a new key (**the safest**) |
| `keep-first` | the first one is kept, the other is thrown away |
| `keep-last` | the last one is kept, the other is thrown away |
| `combine` | the fields of both are put together in one entry |

`combine` refuses two works that are clearly different.
If a value differs between them, add `--prefer first` or `--prefer last`.
With `--removed old.json`, the entries that were thrown away or combined are saved there.

### `duplicates` and `deduplicate`: the same work twice

`duplicates` only **shows** them:

```sh
zettel duplicates refs.bib
```

`deduplicate` **removes** them:

```sh
zettel deduplicate --policy keep-first refs.bib -o clean.bib --removed old.json
```

Its policies are `error`, `keep-first`, `keep-last`, and `combine` (with `--prefer`, as above).
`--threshold` says how alike two titles must be, from 0 to 1.
The default is 0.95.

### `keys`: uniform citation keys

A uniform key is the first author's surname, the year, and a letter, such as `einstein1905a`.

```sh
zettel keys refs.bib -o new.bib
```

| Option | What it does |
|---|---|
| `--scope non-conforming` | changes only the keys that do not look like this (the default) |
| `--scope all` | makes all keys again |
| `--position 2` | changes only the third entry (counting starts at 0) |
| `--forced-key NAME` | uses your key; works for a single entry |
| `--reserved NAME` | does not use this key, because something else has it |

`zettel` prints which keys changed.
Remember to change them in your `\cite{...}` commands too.

### `fetch`: from a DOI to an entry

This is the only command that uses the internet.

```sh
zettel fetch 10.1002/andp.19053221004
zettel fetch 10.1002/andp.19053221004 -o one.bib
zettel fetch YOUR-DOI --provider datacite             # for data sets and the like
```

It asks Crossref, unless you choose `--provider datacite`.
All simple fields of the record are kept, with their names in lower case.

**Careful:** `-o` replaces the file, so do not give it the name of your library.
To add the entry to your library, fetch it into a new file and then `merge`:

```sh
zettel fetch 10.1002/andp.19053221004 -o one.bib
zettel merge --policy rename refs.bib one.bib -o all.bib
```

## LaTeX commands

LaTeX writes a `.aux` file that lists what you cited, and reads a `.bbl` file with the reference list.

| Command | What it does |
|---|---|
| `zettel aux paper.aux` | shows what the document cites |
| `zettel bbl paper.aux` | writes `paper.bbl`, the reference list |
| `zettel bbl-keys paper.bbl` | shows the keys in a `.bbl` file |
| `zettel cited paper.bbl refs.bib -o used.bib` | saves only the works that were cited |

`bbl` finds your library through the `\bibliography{...}` line of your document.
It writes over `paper.bbl`; use `-o -` to see it on the screen instead.
`--style` chooses the style: `abntex2-alpha`, `abntex2-num`, `alpha`, `full`, `ieeestr`, `jhep`, `plain`, `revtex`, `unsrt`, or `auto` (the one your document names).

## Options shared by many commands

For reading:

| Option | What it does |
|---|---|
| `--from FORMAT` | says the format of the input: `bib`, `json`, or `yaml` |
| `--permissive` | reads a damaged file as far as possible, and tells you what it repaired or skipped |
| `--name-field FIELD` | says that this field holds names of people |

For writing:

| Option | What it does |
|---|---|
| `-o FILE` | saves the result in `FILE` |
| `--in-place` | changes the input file (not together with `-o`) |
| `--to FORMAT` | chooses the output format |
| `--tex-accents` | writes `ö` as `{\"o}` in BibTeX |
| `--macros expand` | replaces `@string` shortcuts by their full text |
| `--profile zetteljl2` | writes JSON or YAML as Zettel.jl 2.x expects it |
| `--allow-loss CODES` | accepts losing something (see below) |

`--diagnostics json` works with every command: the messages are then written as JSON, for other programs.

## When something goes wrong

A message looks like this:

```text
refs.bib:34:3: error[bibtex.syntax]: expected `,` or the end of the entry
```

That is: file `refs.bib`, line 34, column 3, and what is wrong there.
`info` is only for your information, `warning` deserves a look, and `error` means the job failed.
The word in brackets is the **code** of the message.

`zettel` does not throw anything away without telling you.
For example, `--in-place` refuses to delete comments or entries that it could not read.
If you do not mind losing them, repeat the command with the codes that the message names:

```sh
zettel normalise refs.bib --in-place --drop-empty --allow-loss bibtex.lossFreeText
```

For scripts, the exit status says how it went:

| Status | Meaning |
|---|---|
| 0 | all went well |
| 1 | the data are wrong, or the job failed |
| 2 | the command was typed wrongly |
| 3 | stopped, because something would be lost |
| 4 | a file or the internet could not be read or written |
