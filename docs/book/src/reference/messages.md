# Messages and exit statuses

zettel tells you what it did, what it doubts, and why it failed.
This page explains how to read those messages, and what to do about each.

## How to read a message

Here is one, from a file with a missing comma:

```text
damaged.bib:34:3: error[bibtex.syntax]: expected `,` or the end of the entry
```

| Part | Meaning |
|---|---|
| `damaged.bib` | the file |
| `34:3` | line 34, character 3 of that line |
| `error` | how serious it is |
| `bibtex.syntax` | the **code**: a fixed name for this kind of message |
| the rest | what happened, in words |

A message may end with the entry and the field concerned, such as `(entry isham1981a, field year)`.
Not every message has a place in a file.
When you merge several files, the message has no file name, and says `input 1`, `input 2`, and so on, counting the files in the order that you gave them.

There are three levels:

- `info` is for your information: something was changed or left out in a harmless way.
- `warning` deserves a look. The job was done, but perhaps not as you meant.
- `error` means that something is wrong. Usually nothing is then written.

The messages appear on the screen apart from the result.
So if you save the result with `>`, the messages do not go into the file.
With `--diagnostics json`, they are written in JSON, for other programs.

Some problems are found before zettel even starts the job, such as a misspelt option.
These messages begin with `error:`, have no code, and show how the command should be written.

## Exit statuses

An **exit status** is a number that a command leaves behind when it ends.
You do not see it unless you ask (in most terminals, with `echo $?` straight after the command).
It matters if you use zettel in a script.

| Status | Meaning |
|---|---|
| `0` | success, possibly with `info` and `warning` messages |
| `1` | the data are wrong, or the job could not be done |
| `2` | the command was written wrongly, or asks for something impossible |
| `3` | stopped, because something would be lost |
| `4` | a file could not be read or written, or an online service could not be reached, refused, or does not know the work |

When there are several errors, the first one decides the number.

## Accepting a loss

zettel does not drop your data without asking.
When the result cannot hold something, or when `--in-place` would delete it, nothing is written and the status is `3`.
You then have three choices:

1. change your file, so that there is nothing to lose;
2. write to another file with `-o`, which keeps the original as it is;
3. accept the loss, by adding `--allow-loss` with the codes that the message names.

For example:

```sh
zettel sort s.bib --in-place
```

```text
s.bib:1:1: info[bibtex.lossFreeText]: text outside entries is not part of the bibliography
error[convert.inPlaceLoss]: nothing is written: --in-place would delete what is not kept (see line 1). Repair the file, write to another with -o, or accept the loss with --allow-loss bibtex.lossFreeText
```

```sh
zettel sort s.bib --in-place --allow-loss bibtex.lossFreeText
```

`--allow-loss all` accepts every loss that can be accepted. Use it with care.
Three errors cannot be accepted, because the result would be unusable: `convert.duplicateKey`, `convert.textInNameField`, and `convert.unfaithful`.

## The codes

The word before the full stop says where the message comes from.
The tables were made from the source code of version 0.1.0.
They may not be complete, and later versions may add codes, so trust the words of the message itself if they differ.

In the tables, "repair" means: correct the file at the place named.

### `cli`: the command and your files

| Code | Meaning | What to do |
|---|---|---|
| `cli.usage` | the command asks for something that cannot be done, such as writing over the input without `--in-place`, or a format that cannot be told | read the message; it says what to add or change |
| `cli.io.read` | a file cannot be read | check its name, and the folder that you are in |
| `cli.io.write` | a file or the screen cannot be written | check that the folder exists and that you may write there |
| `cli.io.changed` | another program saved the file while `add` was waiting for its answer; nothing is written | give the command again |
| `cli.io.missingLibrary` | `bbl` found no library for your document | put the `.bib`, `.json`, or `.yaml` file next to the `.aux` file |
| `cli.notUtf8` | the file is not written in UTF-8, the usual encoding of text | open it in your editor and save it as UTF-8 |
| `cli.renamed` | an entry has a new key | change the key in your `\cite{...}` commands |
| `cli.absent` | `cited` did not find a cited key in the library | add the entry, or check the spelling of the key |
| `cli.noRemoved` | nothing was removed, so the `--removed` file is not written | nothing |

### `bibtex`: reading BibTeX

| Code | Meaning | What to do |
|---|---|---|
| `bibtex.syntax` | the file is not written as BibTeX requires, often a missing comma or brace | repair; or use `--permissive` to keep what can be read |
| `bibtex.tooManyErrors` | so many errors that reading stopped; nothing after this point was read | check that it really is a BibTeX file |
| `bibtex.unclosedComment` | an `@comment` is never closed | close its brace |
| `bibtex.commentedEntry` | an `@comment` holds what looks like an entry; zettel does not read it, although classic BibTeX would | move the entry out of the comment if you want it |
| `yaml.lossComment` | the YAML file has comments, which are not copied | nothing, unless you want to keep them |
| `bibtex.lossFreeText` | there is text between entries, which most commands do not copy | nothing, unless you want to keep it (see above) |
| `bibtex.undefinedMacro` | an abbreviation is used but never defined with `@string` | define it, or put the text in braces |
| `bibtex.redefinedMacro` | an abbreviation is defined twice; the second is renamed, so that each entry keeps its meaning | give the two different names |
| `bibtex.expansionLimit` | abbreviations built from abbreviations grow too large | look for an `@string` that repeats itself many times |
| `bibtex.limit` | an entry has more than 10 000 fields, or the file more than 65 536 abbreviations | check the file for damage |

### `name`: names of people

BibTeX writes names as `Family, Given`, and separates people with `and`.

| Code | Meaning | What to do |
|---|---|---|
| `name.ambiguous` | a name without a comma, in a JSON or YAML file, was read as "given names, then family name" | if it is an institution, or a collaboration that zettel does not [recognise](../ideas/entries.md#collaborations), mark it as such (see [the layouts](files.md)) |
| `name.tooManyCommas` | a name has more than two commas | check for a missing `and` |
| `name.othersNotLast` | `others` stands in the middle of the list | move it to the end |
| `name.trailingComma` | a name ends in a comma, which is dropped | remove the comma |
| `name.empty` | an empty name is skipped | look for a doubled `and` |
| `name.separatorInItem` | a name in a list holds the word `and`; it is kept as one name | split it into two items if it is two people |
| `name.skipped` | a name could not be read and was left out (with `--permissive`) | repair the name |

### `model`: what an entry may hold

| Code | Meaning | What to do |
|---|---|---|
| `model.duplicateKey` | two entries have the same key | rename one, or see [`keys`](commands.md#keys) and [`deduplicate`](commands.md#deduplicate) |
| `model.keyCaseCollision` | two keys differ only in capitals, which classic BibTeX cannot tell apart | rename one |
| `model.duplicateField` | a field appears twice in one entry; with `--permissive`, the first is kept | delete the one you do not want |
| `model.invalidKey` | a key is empty, or has a space, comma, or brace | change the key |
| `model.emptyEntryType`, `model.invalidEntryType` | the entry type (such as `article`) is missing or cannot be written in BibTeX | repair |
| `model.emptyFieldName`, `model.invalidFieldName` | a field name is missing or has a forbidden character; with `--permissive`, it is renamed | repair |
| `model.emptyMacroName`, `model.invalidMacroName`, `model.redefinedMacro`, `model.noMacro` | something is wrong with an abbreviation in a JSON or YAML file | repair |
| `model.emptyName`, `model.othersIsNotAPerson`, `model.nameSeparator` | something is wrong with a name | repair the name |
| `model.namesExpected`, `model.unexpectedNames`, `model.notText` | a list of names stands where text is expected, or the reverse | repair; see `--name-field` |

### `yaml` and `json`: reading YAML and JSON

| Code | Meaning | What to do |
|---|---|---|
| `json.syntax` | the file is not correct JSON | repair, at the line named; a file with one entry per line must be named `.jsonl`, or be read with `--from jsonl` |
| `yaml.syntax` | the file is not correct YAML | repair |
| `json.integerOutOfRange`, `yaml.integerOutOfRange` | a number is too large to be kept exactly | put it in quotes |
| `yaml.multipleDocuments` | the file holds several documents, separated by `---` | keep one per file |
| `yaml.anchor`, `yaml.alias`, `yaml.mergeKey`, `yaml.tag`, `yaml.complexKey` | the file uses advanced YAML features (`&`, `*`, `<<`, `!`, or a list as a name) | write the values out in plain form |
| `yaml.nestingTooDeep` | lists are inside lists more than 128 times | check the file |
| `yaml.nonFiniteFloat` | a value such as infinity or "not a number" | put it in quotes |
| `json.write`, `yaml.write` | the result could not be written; this should not happen | report it |

### `schema`: the layout of JSON and YAML

See [the JSON and YAML layouts](files.md).

| Code | Meaning | What to do |
|---|---|---|
| `schema.unknownShape` | the file is JSON or YAML, but not a bibliography | compare it with the layouts |
| `schema.missingMember` | a required part is missing, such as `key` | add it |
| `schema.unknownMember` | there is a part that the layout does not know, often a misspelling | correct it; with `--permissive`, it is kept under `extensions` |
| `schema.duplicateMember` | a name appears twice in the same block | delete one |
| `schema.invalidType` | a value is of the wrong kind, such as a number or an empty value instead of text | write text in quotes, and `""` for an empty value |
| `schema.numberConverted` | a number was read as text | nothing |
| `schema.invalidVersion` | `schemaVersion` is not a positive whole number | write `1` |
| `schema.unsupportedVersion` | the file was made by a newer version | update zettel |

### `validate`: what `validate` finds

| Code | Meaning | What to do |
|---|---|---|
| `validate.missingField` | a field that this type of entry needs is absent | add it |
| `validate.customType` | the entry type is not a standard one | check the spelling |
| `validate.unreadableDate` | a `year` or `date` is not read as a date | check it; texts such as `in press` are kept as they are |
| `validate.dateConflict` | `year` and `date` disagree | correct one |
| `validate.invalidDoi`, `validate.invalidArxiv`, `validate.invalidIsbn`, `validate.invalidIssn` | the identifier has the wrong form or check digit | compare it with the source |
| `validate.unbalancedBraces` | the braces in a value do not match | repair |
| `validate.missingParent` | `crossref` or `xdata` names an entry that does not exist | add the entry, or correct the key |
| `validate.parentBeforeChild` | the entry named by `crossref` stands above the one that names it | move it below |
| `validate.ambiguousParent` | `crossref` or `xdata` names a key that several entries have | rename them |
| `validate.crossrefCycle` | entries refer to each other in a circle | break the circle |
| `validate.skippedInput` | part of the file could not be read, so the file is not valid | see the warnings above it |

### `normalise`, `sort`, `search`, and `get`

| Code | Meaning | What to do |
|---|---|---|
| `normalise.month`, `normalise.journal`, `normalise.droppedEmpty`, `normalise.fieldOrder` | reports a change that was made | nothing |
| `sort.unusedCriterion` | no entry has the field that you sort by | check the spelling after `--by` |
| `sort.parentAfterChild` | an entry named by `crossref` was moved after those that name it | nothing |
| `search.parentOmitted` | an entry in the result refers to one that is not | get that one too, if you need it |
| `get.notFound` | there is no entry with this key or position | check capitals; positions count from 0 |
| `get.notUnique` | several entries have this key | use `--position` |

### `merge`, `combine`, `resolve`, `references`, and `deduplicate`: joining entries

| Code | Meaning | What to do |
|---|---|---|
| `merge.conflict` | different entries share a key, and the policy is `error` | choose another `--policy` |
| `merge.renamed` | an entry got a new key | update your `\cite{...}` commands |
| `merge.identical` | an entry that repeats another exactly was left out | nothing |
| `merge.ambiguousReference`, `key.ambiguousReference` | a `crossref` could mean several entries and was left as it was | check it |
| `merge.renamedMacro` | two files define an abbreviation differently; one is renamed | nothing |
| `merge.repeatedPreamble`, `merge.repeatedComment` | a repeated `@preamble` or comment is kept once | nothing |
| `merge.extensionConflict` | the files disagree about extra data in `extensions` | add `--prefer` |
| `merge.extensionOverridden` | one of two different values of extra data was kept | check it |
| `combine.distinctWorks` | entries with one key are clearly different works | use `--policy rename` |
| `combine.conflict` | two values differ | add `--prefer first` or `--prefer last`, or use another policy |
| `combine.overridden` | one of two different values was discarded | check that the right one was kept |
| `resolve.removed` | an entry was dropped in favour of another | check it; `--removed` saves what was dropped |
| `references.rewritten` | a `crossref` or similar field now names the new key | nothing |
| `deduplicate.found` | there are duplicates, and the policy is `error` | look with `duplicates`, then choose a policy |

### `key`: making citation keys

| Code | Meaning | What to do |
|---|---|---|
| `key.notGenerated` | no key could be made, usually because there is no year of four digits | add the year |
| `key.taken` | the key that you chose is in use | choose another |
| `key.invalid` | the key that you chose has a forbidden character, such as a space | choose another |
| `key.forcedNeedsOneEntry` | `--forced-key` needs exactly one entry | add `--position` |
| `key.noSuchEntry` | there is no entry at that position | positions count from 0 |

### `aux` and `bbl`: LaTeX

| Code | Meaning | What to do |
|---|---|---|
| `aux.missingInput` | the `.aux` file includes another file that is not there | run LaTeX again |
| `aux.tooManyInputs` | more than 1000 included files | check the `.aux` file |
| `aux.biblatex`, `bbl.biblatex` | the document uses `biblatex`, which is not supported | use BibTeX, or `biblatex`'s own tools |
| `bbl.absent` | a cited key is not in the library | add the entry, or correct the key |
| `bbl.empty` | nothing is cited | cite something and run LaTeX again |
| `bbl.duplicateKey` | the library has a key twice; the last entry is used | remove one |
| `bbl.unknownStyle` | the style that the document names is not known | add `--style` |
| `bbl.unusableKey` | a key has a character that LaTeX cannot take, such as `%` or `#` | change the key |
| `bbl.unbalancedBrace`, `bbl.unbalancedPreamble` | braces do not match in a value or in `@preamble` | repair |
| `bbl.unmatchedDollar`, `bbl.unmatchedDelimiter`, `bbl.loneBackslash` | a mathematics sign or a backslash has no partner | repair |
| `bbl.controlCharacter` | invisible characters that TeX cannot read were left out | delete them from the library |
| `bbl.nonAscii` | LaTeX may not know some letter or symbol | check how it prints |

### `convert`: writing the result

The codes beginning with `convert.loss` are errors, and become warnings when you accept them with `--allow-loss`.
`convert.lossMacros` is only `info` when you asked for `--macros expand`.

| Code | Meaning | What to do |
|---|---|---|
| `convert.inPlaceLoss` | `--in-place` would delete something | see [accepting a loss](#accepting-a-loss) |
| `convert.lossMacros` | the abbreviations would be lost | add `--macros expand`, or accept |
| `convert.lossPreambles`, `convert.lossComments` | `@preamble` or comments cannot be written | accept, or choose another format |
| `convert.nameFields` | a `.jsonl` file cannot say which unusual fields hold names (only `info`) | read it back with `--name-field` |
| `convert.lossExtensions` | the extra data in `extensions` cannot be written | write JSON or YAML, or accept |
| `convert.lossName` | a name would be read back differently | write the name more clearly |
| `convert.lossText` | a value would be read back differently, for instance because of a single `$` | repair the value, or accept |
| `convert.lossBraces` | unmatched braces cannot be written in BibTeX | repair |
| `convert.lossWhitespace` | BibTeX would squeeze or trim spaces | accept, or edit the value |
| `convert.duplicateKey` | the Zettel.jl layout cannot hold a key twice | rename one entry |
| `convert.textInNameField` | a field of names holds plain text | write it as a list of names |
| `convert.unfaithful` | BibTeX cannot express this so that it reads back the same | write JSON or YAML |
| `convert.undeclaredNameField` | BibTeX does not record that this field holds names | read it back with `--name-field` |
| `convert.nonAscii` | a letter has no TeX command and stays as it is | nothing, unless your BibTeX fails on it |
| `convert.reorderedCrossref` | entries named by `crossref` were moved down | nothing |

### `add`: adding a publication

| Code | Meaning | What to do |
|---|---|---|
| `add.needsChoice` | similar or conflicting entries were found, and zettel does not decide for you | read what speaks for and against each, then give `--key` or `--new` |
| `add.noSuchKey` | no entry has the key that you gave | check the key |
| `add.ambiguousKey` | several entries have the key that you gave | give them different keys first |
| `add.noSuchField` | the record has no such field to replace yours | choose one of the fields listed |
| `add.unlikeEntry` | nothing says that the entry you chose is this work | check before you use `--in-place` |
| `add.typeDiffers` | your entry and the record have different types; yours is kept | change it by hand if you like |

### `rename` and `remove`

| Code | Meaning | What to do |
|---|---|---|
| `rename.noSuchKey`, `remove.noSuchKey` | no entry has the key that you gave | check the key, with its capitals |
| `rename.ambiguousKey`, `remove.ambiguousKey` | several entries have the key | use `deduplicate`, or edit the file |
| `rename.invalidKey` | the new key has a forbidden character, or is empty | choose another |
| `rename.keyTaken` | another entry has the new key | choose another |
| `remove.referenced` | another entry refers to the one that you want to remove | remove both, or give `--force` |
| `remove.dangling` | the removal, forced, leaves a reference to nothing | correct the `crossref` or `xdata` field named |

### `provider`: the online services

These appear with [`fetch`](commands.md#fetch) and [`add`](commands.md#add).

| Code | Meaning | What to do |
|---|---|---|
| `provider.invalidDoi` | what you gave is not a DOI | copy it again |
| `provider.transport` | the service could not be reached | check your connection, and try again |
| `provider.status` | the service refused; `404` means that it does not know the DOI, `401` that the SciX token is wrong, and `429` that it was asked too often | check the DOI or the token, try `--provider datacite`, or wait |
| `provider.notFound` | the service does not know the work | check the identifier |
| `provider.notUnique` | the service has several records for the identifier | use another identifier, such as the DOI |
| `provider.refused` | the service answered with an error, which is quoted | check the identifier |
| `provider.wrongSource` | the service does not take this kind of identifier | leave out `--provider` |
| `provider.missingToken` | SciX needs a token | set `SCIX_TOKEN` |
| `provider.invalidJson`, `provider.missingObject`, `provider.invalidFeed` | the answer of the service was not understood | try again later |
| `provider.doiMismatch` | the record carries another DOI than the one you asked for | check that it is the work you want |
| `provider.unknownType`, `provider.typeAsMisc` | BibTeX has no matching type, so the entry is `misc` | change the type by hand if you like |
| `provider.missingField`, `provider.yearFromDate` | something is absent from the record, or was taken from a related date | complete it by hand |
| `provider.invalidName`, `provider.literalName`, `provider.parsedName` | a name was skipped, kept whole, or split by rule | check the names |
| `provider.dropped`, `provider.extraValues` | part of the record was not imported | add it by hand if you need it |
| `provider.markup`, `provider.tex` | the text holds formatting marks or TeX commands, kept as written | read the text before LaTeX does |
| `provider.decodedReference` | special characters written as codes were turned into letters | nothing |

### `request`: an impossible request

| Code | Meaning | What to do |
|---|---|---|
| `request.invalid` | a value is out of range, such as `--threshold 2` | give a value in range |
| `request.inputCount` | the job has no file to read; for `bbl`, the `.aux` file names no bibliography | add `\bibliography{...}` to the document and run LaTeX again |

A few other codes exist only for programmers who call zettel from their own programs: `bibtex.encoding`, `bibtex.editTarget`, `encoding.notUtf8`, `provider.invalidHeader`, `provider.unknownProvider`, `request.tooLarge`, `request.unsupportedVersion`, `internal.panic`, `internal.serialise`, and `internal.thread` (a code beginning with `internal.` means a fault in zettel itself: please report it).
See [the chapters for programmers](../developers/overview.md).
