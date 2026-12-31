# Check a file

A bibliography can be broken in ways that are hard to see: one missing comma can make an entry unreadable, and a field typed twice hides one of the two values.
It is better to find this out before LaTeX does, or before the file goes to a co-author.
Checking changes nothing, so you can run it as often as you like.

The examples use `examples/clean/damaged.bib`, a file from the source code of zettel that holds six classic works and was damaged on purpose.
Work on a copy of it:

```sh
cd examples/clean
cp damaged.bib library.bib
```

## The command

```sh
zettel validate library.bib
```

```text
library.bib:34:3: error[bibtex.syntax]: expected `,` or the end of the entry
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
library.bib:72:3: error[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
```

Each line is one message.
Take the first one apart:

| Part | Meaning |
|---|---|
| `library.bib:34:3` | the file, the line, and the position in the line |
| `error` | how serious it is |
| `[bibtex.syntax]` | the code, a fixed name for this kind of problem |
| the rest | what is wrong |

There are three degrees of seriousness.
An `error` means that the file is not valid, a `warning` is something you should look at but that does not stop you, and `info` only tells you something.

The line number says where zettel noticed the problem, which is not always where you made it.
Line 34 starts with `adsurl`, and nothing is wrong with it.
The fault is at the end of line 33, where the comma after `{Pergamon Press}` is missing.
When a line looks fine, look at the one above.

## Repair the file

zettel does not guess what you meant, so you repair the file yourself.
Open `library.bib` in a text editor, and:

1. add a comma at the end of line 33, after `publisher = {Pergamon Press}`;
2. near the end of the file, delete one of the two `year` lines.

Then check again.

```sh
zettel validate library.bib
```

```text
{
  "valid": true
}
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
```

`"valid": true` is the answer you want.
The remaining message is only information: the first line of the file is a comment, and a comment does not belong to any entry.
It matters when you rewrite the file, as [tidy a file](tidy.md) explains.

## What is checked

A file that is valid has no errors; it may still have warnings.

| What zettel looks for | Degree |
|---|---|
| an entry that cannot be read, for instance after a missing comma or brace | error |
| the same field twice in one entry | error |
| the same citation key on two entries | error |
| a `crossref` or `xdata` field that names an entry that is not there, or that is in the file more than once | error |
| entries that refer to each other in a circle through `crossref` | error |
| a shortcut (a `@string` name) that is used but never defined | error |
| a field that the entry type needs, such as the journal of an article | warning |
| a DOI, ISBN, ISSN, or arXiv number with the wrong form or check digit | warning |
| a year or date that cannot be read, or two that disagree | warning |
| two keys that differ only in capitals | warning |
| an entry type that is not one of the standard BibTeX types | info |

For example, if you delete the `journal` line of `einstein1905a`, the file stays valid, but you are told:

```text
warning[validate.missingField]: required field journal or journaltitle is absent (entry einstein1905a)
```

Messages of this kind name the entry rather than a line.

It is worth stressing what this check cannot do.
It tells you whether the file is well formed, not whether it is true: a wrong year, a misspelt author, or a DOI that has the right shape but points elsewhere will all pass.
It does not look for the same work entered twice either; for that, see [merge files and remove duplicates](merge.md).

## Variations

### See what else is wrong behind an error

When part of a file cannot be read, zettel stops before the checks on the contents.
With `--permissive`, it skips what it cannot read and checks everything else.
Start again from the damaged file to see this:

```sh
cp damaged.bib library.bib
zettel validate --permissive library.bib
```

```text
{
  "valid": false
}
library.bib:34:3: warning[bibtex.syntax]: expected `,` or the end of the entry
library.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
library.bib:72:3: warning[model.duplicateField]: field "year" is repeated: the first one is kept (entry isham1981a, field year)
error[validate.skippedInput]: part of the input was not read (see the warnings): the file is not valid
```

The two errors are now warnings, and the answer is still `false`, because part of the file was not read.

You can add `--permissive` to the other commands too, but be careful: what is skipped may be missing from the result.
The whole entry `ginzburg1969a` is skipped, not only the text after the missing comma.
If you ask for the file to be replaced, zettel usually refuses:

```sh
zettel normalise --permissive --in-place library.bib
```

```text
...
error[convert.inPlaceLoss]: nothing is written: --in-place would delete what is not kept (see line 34, 1, 72). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText,bibtex.syntax,model.duplicateField
```

Repairing by hand is the safe route.
The option `--allow-loss`, with the codes from the message, goes ahead anyway, and what could not be read is gone.

There is one known flaw.
`zettel convert --permissive --in-place` on a BibTeX file keeps an unreadable entry as it is, but removes the second copy of a repeated field without asking — even when the two values differ.
Keep a copy of the file before you use these two options together.

### Use the answer in a script

A script can read the exit status, a number that every command leaves behind: it is 0 when the file is valid and 1 when it is not.
For programs that need the messages themselves, `--diagnostics json` writes them in the JSON format; see [messages and exit statuses](../reference/messages.md).

## If something goes wrong

| Message | What to do |
|---|---|
| `cannot read library.bib: No such file or directory` | Check the spelling, and that the terminal is in the folder that holds the file. |
| `cannot tell the format of library.txt` | The name does not end in `.bib`, `.json`, or `.yaml`. Add `--from bib` (or `json`, or `yaml`). |
| `library.bib is not UTF-8` | The file uses an old way of storing accented letters. Open it in your editor and save it as UTF-8. |
| `expected a field name or the end of the entry` | Look for a missing closing brace, or a `%` comment inside an entry, which zettel does not accept. |
| `macro "January" is not defined` | A value without braces is read as a shortcut. Write `{January}`, or one of `jan` to `dec` without braces. |
| `the key "..." is repeated` | Two entries share a key. Rename one of them, and update your `\cite` commands if needed. |

Once the file is valid, you can [tidy it](tidy.md).
