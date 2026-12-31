# Why zettel sometimes refuses

A bibliography is the product of years of small additions, and a tool that silently drops part of it does more harm than one that stops.
zettel therefore prefers to stop and say why.
The refusals follow three rules, and there are a few gaps that you should know about.

## Rule 1: your file changes only if you ask

| You add | The result goes | Your file |
|---|---|---|
| nothing | to the screen | untouched |
| `-o new.bib` | into `new.bib` | untouched |
| `--in-place` | back into your file | replaced |

Naming your own file after `-o` is refused; `--in-place` is the way to say that you mean it.
`--in-place` keeps no copy of the old version, so make one yourself.

To try what follows, copy three example files into a new folder:

```sh
mkdir ~/zettel-safety
cd ~/zettel-safety
cp ~/Zettel/examples/clean/damaged.bib .
cp ~/Zettel/examples/convert/refs.bib ~/Zettel/examples/convert/preamble.bib .
```

## Rule 2: a damaged file is not half read

Suppose that one comma is missing somewhere in a long file.
By default zettel is *strict*: it lists what it finds wrong and writes nothing.
You can see this with `damaged.bib`, which was damaged on purpose.

```sh
zettel validate damaged.bib
```

```text
damaged.bib:34:3: error[bibtex.syntax]: expected `,` or the end of the entry
damaged.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
damaged.bib:72:3: error[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
```

A message gives the file, the line, the position in the line, how serious it is, a short code in square brackets, and an explanation.
For a missing comma, look at the line named and at the one above it.

The option `--permissive` asks zettel to carry on and keep what it can.
Use it with care, because what it cannot read is left out.

```sh
zettel normalise damaged.bib --permissive -o salvaged.bib
grep -c '^@' damaged.bib salvaged.bib
```

```text
...
damaged.bib:6
salvaged.bib:5
```

The second line counts the lines that begin with `@`, which in this file is the number of entries.
One entry is gone: the whole of `ginzburg1969a`, which has the missing comma.
The warning gives the line but does not name the entry.
Repairing the file by hand is almost always the better choice.

## Rule 3: nothing is thrown away without your consent

### When a file would be replaced

The example `refs.bib` begins with a line of explanation that belongs to no entry.
zettel cannot carry that line into a sorted file, so it does not replace the original:

```sh
zettel sort refs.bib --in-place
```

```text
refs.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
error[convert.inPlaceLoss]: nothing is written: --in-place would delete what is not kept (see line 1). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText
```

If you do not mind losing that line, repeat the command with the code that the message names:

```sh
zettel sort refs.bib --in-place --allow-loss bibtex.lossFreeText
```

### When a format cannot hold something

The same happens when the format you ask for has no room for part of your data.
The older layout of Zettel.jl, for instance, has no place for `@preamble` or `@string`:

```sh
zettel convert preamble.bib -o old.json --profile zetteljl2
```

```text
error[convert.lossMacros]: macros are expanded and `strings` is omitted
error[convert.lossPreambles]: Zettel.jl files cannot hold `@preamble`
```

(A *macro* is another word for an `@string` shortcut.)
To go ahead, add `--allow-loss` with the codes, separated by commas: `--allow-loss convert.lossMacros,convert.lossPreambles`.
`--allow-loss all` accepts any loss, including ones you have not seen yet, so naming the codes is safer.

## What zettel does not protect you from

These are gaps, and it is better to hear of them here than to discover them.

- **A field typed twice, with `convert`.** `zettel convert --permissive --in-place` removes the second copy of a repeated field, even when the two values differ, and only warns. This is a flaw.
- **`>` onto your own file.** In a terminal, `zettel sort refs.bib > refs.bib` leaves `refs.bib` empty: the terminal wipes the file before zettel can read it, and no message appears. Use `-o` or `--in-place`.
- **`-o` onto another file.** An existing file that you name after `-o`, other than the one being read, is replaced without a question. So is a file named after `--removed`.
- **The `.bbl` file of LaTeX.** `zettel bbl paper.aux` writes `paper.bbl` even without `-o`, replacing the one that is there. See [Use zettel with LaTeX](../tasks/latex.md).
- **Loose text, when writing a new file.** With `-o`, the lines that belong to no entry are left out, and you get only an `info` message. The exception is `zettel convert` from BibTeX to BibTeX, which keeps them.
- **Comments in YAML.** Lines beginning with `#` are dropped without any message, even with `--in-place`.
- **Appearance.** `--in-place` rewrites the whole file in zettel's own layout, with accented letters as letters.

The habit that covers all of these is to keep a copy, or to keep the file under version control such as `git`.

The meaning of each message and of the number with which a command ends is listed in [Messages and exit statuses](../reference/messages.md).

Next: [Check a file](../tasks/check.md).
