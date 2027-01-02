# Sort, search, and rename keys

Once a bibliography has a few hundred entries, scrolling through it is no longer a good way to find anything.
Citation keys that were typed by hand, years apart, also stop following any pattern.
This chapter covers four commands: `sort` to order the entries, `search` and `get` to find them, and `keys` to give them uniform citation keys.

The examples use `library.bib`, in the folder `examples/query` of the source code: six classic works, most of them given untidy keys on purpose.

```sh
cd examples/query
```

None of these commands touches your file unless you ask.
The result is printed on the screen, or saved with `-o`.
It is written in zettel's own layout, so [some things look different](tidy.md#what-rewriting-changes), and comments between entries are not carried over.

## Put the entries in order

```sh
zettel sort library.bib --by year --descending -o sorted.bib
```

The new file has the newest work first.
Its entries now start in this order:

```text
@proceedings{oxford2,
@inproceedings{icrc1900a,
@book{Ginzburg:1969,
@article{wavemechanics,
@phdthesis{finsler-thesis,
@article{einstein1905a,
```

After `--by` you can write `key`, `type`, `year`, `author`, or the name of any field.
Without `--by`, entries are sorted by citation key, and without `--descending` they go from A to Z, or from old to new.
Repeat `--by` to break ties: `--by author --by year` sorts by author, and the works of one author by year.
Entries that lack what you sort by go last, in either direction.

One exception follows from BibTeX itself.
An entry that others point to with `crossref` is placed after them, wherever the sorting would have put it.

## Find entries

```sh
zettel search library.bib schrodinger
```

```bibtex
@article{wavemechanics,
	author = {Schr{\"o}dinger, E.},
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

The file spells the name `Schr\"odinger`, yet you do not have to: capitals and accents are ignored.
Every entry that matches is shown, so the result is itself a bibliography, which you can save with `-o`.

You can narrow the search.
When you give several conditions, an entry must meet all of them.

| To find entries | Add |
|---|---|
| with two words, anywhere | `annalen quantisierung` |
| with a phrase | `"cosmic rays"`, in quotation marks |
| with a text in one field | `--field journal=physik` |
| of one type | `--entry-type book` |
| where a whole value, or a whole name, is exactly your text | `--exact`, as in `--field "editor=Roger Penrose" --exact` |
| with the same capitals and accents | `--case-sensitive` |

A search that finds nothing is not an error: you get an empty result and no message.

## See one entry

If you know the citation key, ask for it:

```sh
zettel get library.bib --key finsler-thesis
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

Here the key must match exactly, capitals included.
Instead of a key you can give a place in the file with `--position`, counting from 0, so that `--position 0` is the first entry.

## Make the citation keys uniform

A uniform key is the surname of the first author, the year, and a letter, such as `einstein1905a`.
The letter tells apart two works by the same name in the same year.

Changing a key has a consequence: every `\cite` that uses the old one stops working.
zettel does not edit your `.tex` files, so keep the list of changes.

```sh
zettel keys library.bib -o keyed.bib
```

```text
info[cli.renamed]: citations to "wavemechanics" should now use "schrodinger1926a" (entry at position 1)
info[cli.renamed]: citations to "Ginzburg:1969" should now use "ginzburg1969a" (entry at position 2)
info[cli.renamed]: citations to "finsler-thesis" should now use "finsler1918a" (entry at position 4)
info[cli.renamed]: citations to "oxford2" should now use "entry1981a" (entry at position 5)
```

To save these lines in a file, add `2> renamed.txt` at the end of the command.
The `2>` sends the messages there instead of to the screen.
Within the bibliography itself, `crossref` and `xdata` fields that name an old key are updated for you.

Two things in this output may surprise you.
The last entry became `entry1981a` because it has editors but no author.
And `icrc1900a` was left alone, although it is a work from 1977 by Axford and others: by default, only keys that do not have the right _shape_ are changed, and this one does.

### Other choices

Each option below is added to `zettel keys library.bib -o keyed.bib`.

| Option | Why you would want it |
|---|---|
| `--scope all` | checks every entry, so `icrc1900a` becomes `axford1977a` |
| `--position 4` | changes one entry only (counting from 0); may be repeated |
| `--position 5 --forced-key isham:qg2` | gives one entry a key of your own choosing |
| `--reserved finsler1918a` | avoids a key that is already used elsewhere, say in another file |

Accents are dropped from names, so `Schrödinger` gives `schrodinger`, not `schroedinger`.
If an entry has a `collaboration` field, the name of the collaboration is normally used instead of the first author.
A first author that is a [collaboration](../ideas/entries.md#collaborations) gives the same short name, such as `cms`.

## If something goes wrong

| Message or symptom | What to do |
|---|---|
| `warning[sort.unusedCriterion]: no entry has "..."` | Probably a misspelt field name after `--by`. |
| `search` shows nothing | Check the field name after `--field`: a misspelt one finds nothing, without a warning. |
| `search needs a TEXT, a --field, or an --entry-type` | Say what to look for. |
| `no entry has the key "..."` | Check the capitals, or use `search` to find the key. |
| `--in-place would drop the entries that are not selected` | `search` and `get` cannot replace your file. Use `-o` with a new name. |
| `the entry has no four-digit year to generate a key from` | The entry keeps its old key. Add a `year` and run again. |
| `the key ... is in use` | Choose another key after `--forced-key`. |
| `a forced key applies to exactly one entry` | Add `--position` to say which entry. |

The next step, when you have more than one file, is to [merge them and remove duplicates](merge.md).

## Rename one entry

`keys` renames entries by rule.
To choose one key yourself, use `rename`.
The library in `examples/edit`, here called `refs.bib`, has a volume of proceedings, `OldProceedings`, and a paper in it that names the volume in its `crossref` field:

```sh
zettel rename refs.bib OldProceedings icrc1977
```

```text
Rename OldProceedings to icrc1977
  and the reference to it in axford1977a
Nothing was written: add --in-place to make this change.
```

Read the preview, then give the command again with `--in-place`.
The paper's `crossref` follows the new key, so the two stay connected.
Your `.tex` files do not: change their `\cite{OldProceedings}` yourself.

## Remove entries

```sh
zettel remove refs.bib icrc1977
```

```text
error[remove.referenced]: "icrc1977" is referred to by axford1977a: remove those entries too, or force the removal
```

zettel refuses, because the paper would be left pointing at nothing.
Name both to remove both:

```sh
zettel remove refs.bib icrc1977 axford1977a --in-place
```

The rest of the file, comments included, stays as it was.
The blank lines around a removed entry stay too, so you may want to delete them by hand.
