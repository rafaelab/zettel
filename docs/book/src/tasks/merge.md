# Merge files and remove duplicates

You have your own bibliography, and a colleague sends you theirs.
Gluing the two files together causes two different kinds of trouble.
Two entries may carry the same *key* — the name that you type in `\cite{...}` — so that LaTeX cannot tell them apart.
And one work may be entered twice, under two different keys.

zettel treats these separately: `merge` deals with keys, whereas `duplicates` and `deduplicate` deal with works.

The files used here are in `examples/merge`: `mine.bib` and `theirs.bib`.
The works are classics, but the differences between the two copies were made up for the example.
Work on a copy of the folder.

## Join two files

```sh
zettel merge --policy rename mine.bib theirs.bib -o all.bib
```

```text
warning[merge.renamed]: input 2: "andp" is renamed andp_2 (entry andp_2)
warning[merge.renamed]: input 2: "ginzburg1969a" is renamed ginzburg1969b (entry ginzburg1969b)
info[cli.renamed]: citations to "andp" should now use "andp_2" (entry at position 3)
info[cli.renamed]: citations to "ginzburg1969a" should now use "ginzburg1969b" (entry at position 5)
```

The result, `all.bib`, holds all seven entries, and your two files are unchanged.
A *policy* is the rule for what happens when different entries share a key, and zettel requires you to choose one.
With `rename`, everything is kept and the later entry gets a new key.

Read the last two lines with care.
In `theirs.bib`, the key `andp` belongs to Schrödinger's paper; in `mine.bib`, it belongs to Einstein's.
Change `\cite{andp}` to `\cite{andp_2}` only where you meant the entry of the *second* file.

If two entries have the same key *and* the same content, only one is kept, whatever the policy.

## Choose another policy

| Policy | What happens to a shared key | When you want it |
| --- | --- | --- |
| `error` | Nothing is written; the keys are named | To see the clashes first |
| `rename` | Both entries are kept; the later one is renamed | When in doubt |
| `keep-first` | The entry from the earlier file is kept, the other dropped | Your file is the reliable one |
| `keep-last` | The entry from the later file is kept, the other dropped | Their file is the reliable one |
| `combine` | One entry with the fields of both | Two copies of one work |

To look before you act:

```sh
zettel merge --policy error mine.bib theirs.bib
```

```text
error[merge.conflict]: different entries share the keys andp, ginzburg1969a: choose a conflict policy
```

Note that `keep-first` and `keep-last` look at the key alone.
Here they would throw away a whole paper, because `andp` names two different works.

`combine` refuses to unite entries that are plainly different works:

```sh
zettel merge --policy combine mine.bib theirs.bib
```

```text
error[combine.distinctWorks]: the entries with the key "andp" are different works and are not combined: use the policy `rename`
```

For two copies of one work it does what you expect.
If the copies disagree on some value, you must also say whose value wins, with `--prefer first` or `--prefer last`.
You can try it on the two copies of one book, taken out with `get`:

```sh
zettel get --key ginzburg1969a mine.bib -o ours.bib
zettel get --key ginzburg1969a theirs.bib -o other.bib
zettel merge --policy combine --prefer first ours.bib other.bib -o ginzburg.bib
```

```text
warning[combine.overridden]: `title` differs between "ginzburg1969a" and "ginzburg1969a": the first value is kept (entry ginzburg1969a)
warning[resolve.removed]: entry 1 ("ginzburg1969a") is removed in favour of entry 0 ("ginzburg1969a") (entry ginzburg1969a)
```

The messages count entries from 0, through all the files in the order given.
`--prefer` does not change which entry the other policies keep, and no message tells you so.

## Find works entered twice

No policy of `merge` notices that `andp` and `Einstein:1905` in `all.bib` are the same paper.
`duplicates` does.
It only reports, and changes nothing:

```sh
zettel duplicates all.bib
```

```json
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

Each *group* is a set of entries that seem to be one work.
The full output has three: `andp` with `Einstein:1905`, `ginzburg1969a` with `ginzburg1969b`, and `axford1977a` with `Axford:1977`.
The reason tells you why:

| Reason | The entries share |
| --- | --- |
| `identical` | the type and all fields |
| `doi` | the DOI, the permanent identifier of a publication |
| `arxiv` | the arXiv identifier |
| `metadata` | year, names, and title |

`duplicates` reads one file only, so merge first.

## How zettel decides that two entries are one work

Keys play no part.
Capital letters, accents, braces, and punctuation are ignored, so `K\"orper`, `Körper`, and `KORPER` count as the same word.

Two entries are taken to be one work if they are identical, or have the same DOI or arXiv identifier, or agree in their *metadata*.
The last case requires all of the following:

- the same year;
- the same authors (or editors, if there are no authors): as many of them, with the same surnames, and with given names that do not contradict each other — `A.` agrees with `Albert`, and a list ending in `and others` may be the shorter one;
- the same title, or a nearly identical one, in which case the volume or first page must also agree;
- no disagreement in volume or first page;
- journals (or book titles) that are alike, if both entries name one.

Some differences rule a pair out, whatever else it shares:

- two different DOIs, or two different arXiv identifiers;
- titles with different words or numbers, such as Part I and Part II (small differences of spelling, such as *-ise* against *-ize*, are tolerated);
- a different chapter, issue number, edition, or article number;
- one entry is a whole book or proceedings, and the other a part of one;
- one entry refers to the other with `crossref` or `xdata`.

In this list, a value that one of the two entries lacks does not count as a difference.

These rules lean towards caution, and therefore miss some pairs.
Without a shared identifier, `Ann. Phys.` and `Annalen der Physik` are not alike, and the pair goes unreported.
A preprint and the published paper are never paired if each carries its own DOI.
Nor are `Körper` and its transliteration `Koerper` the same word.
An empty report is therefore no proof that there are no duplicates.

The option `--threshold`, a number between 0 and 1 (by default 0.95), sets how alike titles and journal names must be.
A lower value finds more pairs, and also more false ones.
It never overrides the list of differences above.

## Remove the duplicates

`deduplicate` finds the same groups and resolves them.
It has the policies `error`, `keep-first`, `keep-last`, and `combine`; there is no `rename`.
Here we want our values and keys, with the gaps filled from the other copy:

```sh
zettel deduplicate --policy combine --prefer first all.bib -o clean.bib --removed removed.json
```

```text
warning[resolve.removed]: entry 4 ("Einstein:1905") is removed in favour of entry 0 ("andp") (entry Einstein:1905)
warning[combine.overridden]: `title` differs between "ginzburg1969a" and "ginzburg1969b": the first value is kept (entry ginzburg1969a)
warning[resolve.removed]: entry 5 ("ginzburg1969b") is removed in favour of entry 1 ("ginzburg1969a") (entry ginzburg1969b)
warning[resolve.removed]: entry 6 ("Axford:1977") is removed in favour of entry 2 ("axford1977a") (entry Axford:1977)
info[cli.renamed]: citations to "Einstein:1905" should now use "andp" (entry at position 4)
info[cli.renamed]: citations to "ginzburg1969b" should now use "ginzburg1969a" (entry at position 5)
info[cli.renamed]: citations to "Axford:1977" should now use "axford1977a" (entry at position 6)
```

`clean.bib` has four entries.
The `info` lines list the citations to change in your documents.

`--removed removed.json` keeps a record, so that no value is lost for good.
It holds the entries that disappeared and, with `combine`, also the earlier state of any entry that gained or changed a field.
It works with `merge` too.

## If something goes wrong

| Message | What to do |
| --- | --- |
| `error[merge.conflict]` | Different entries share a key: choose another `--policy` |
| `error[combine.distinctWorks]` | The shared key names two works: use `--policy rename` |
| `error[combine.conflict]` | The copies disagree: add `--prefer first` or `--prefer last`, or use `keep-first` |
| `error[deduplicate.found]` | This is what `--policy error` does when there are duplicates: it lists them |
| `refusing to overwrite the input` | Give `-o` a new file name |
| `unexpected argument` after `duplicates` | It takes one file: merge first |
| `info[cli.noRemoved]` | Nothing was removed, so no record was written |

If a file cannot be read at all, see [check a file](check.md).

Next: [get an entry from a DOI](fetch.md).
