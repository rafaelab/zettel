# Use zettel with LaTeX

When you run LaTeX on `paper.tex`, it writes a second file, `paper.aux`: a list of notes to itself.
Among them are the keys that you cited, the style that you asked for with `\bibliographystyle`, and the library named by `\bibliography`.
Normally the program BibTeX reads these notes and writes a third file, `paper.bbl`, which contains the reference list as LaTeX code, one `\bibitem` per work.
On its next run, LaTeX copies that list into your document.

zettel can write the `.bbl` in place of BibTeX, and it can tell you what these two files contain.

**Its layouts are its own, simple ones.**
They are *not* the BibTeX styles of the same names.
If a journal or a university prescribes a style, keep using BibTeX.

The files used here are in `examples/latex`; work on a copy of the folder.
The `.aux` files there were written by hand, so you do not need LaTeX to follow along.

## Make the reference list

`paper.aux` cites three works, names a style and a library (`refs.bib`), and includes a second file, `appendix.aux`, which cites more — among them `nobody1900a`, a key that is in no library on purpose.

```sh
zettel bbl paper.aux
```

```text
warning[bbl.absent]: no entry has this key (entry nobody1900a)
```

This writes `paper.bbl` next to `paper.aux`, **replacing any `.bbl` that was there**.
Its beginning reads:

```text
\begin{thebibliography}{6}

\bibitem{schroedinger1926a}
Schr\"odinger, E.. Quantisierung als Eigenwertproblem. \emph{Annalen der Physik}, 384(6):489--527, 1926.
...
```

With your own document, the sequence is:

```sh
pdflatex paper
zettel bbl paper.aux
pdflatex paper
pdflatex paper
```

Do not run BibTeX afterwards, as it would overwrite the file.
The same holds for editors and build tools that run BibTeX for you.

A cited key that is missing does not stop zettel: the list then reads `Absent entry for nobody1900a.`
So read the warnings.

The library is looked for beside the `.aux` file.
For `\bibliography{refs}`, zettel takes the first of `refs.json`, `refs.yaml`, `refs.yml`, and `refs.bib` that exists.
A forgotten `refs.json` therefore hides your `refs.bib`.

To see the list on the screen without writing a file, add `-o -`.

## Choose a style

Without further instruction, zettel uses the style named in the `.aux` file.
With `--style` you choose another:

```sh
zettel bbl paper.aux --style alpha -o alpha.bbl
```

| Style | Order | Labels in the text |
| --- | --- | --- |
| `unsrt`, `ieeestr`, `jhep`, `revtex`, `abntex2-num` | as cited | numbers |
| `plain` | by author | numbers |
| `alpha`, `abntex2-alpha` | by author | like `Ein05` |
| `full` | by author | numbers, and every field is printed |

The styles in one row give identical output.
To see how far this is from BibTeX, compare the two versions of one reference, both obtained with `unsrt`.
BibTeX writes:

```text
A.~Einstein.
\newblock Zur elektrodynamik bewegter k\"orper.
\newblock {\em Annalen der Physik}, 322(10):891--921, 01 1905.
```

and zettel writes:

```text
Einstein, A.. Zur Elektrodynamik bewegter K\"orper. \emph{Annalen der Physik}, 322(10):891--921, 1905.
```

A style that zettel does not know is an error.
The file `revtex.aux` asks for `apsrev4-2`:

```sh
zettel bbl revtex.aux -o -
```

```text
error[bbl.unknownStyle]: unknown style "apsrev4-2"; the styles are abntex2-alpha, abntex2-num, alpha, full, ieeestr, jhep, plain, revtex, unsrt
```

You can still ask for one of the styles above, for instance with `--style revtex`.

## What the plain layouts leave out

All styles but `full` print the authors, and then:

| Type of entry | What follows the authors |
| --- | --- |
| `article` | title, journal, volume, number, pages, year |
| `book` | title, publisher, year |
| `inproceedings`, `incollection` | title, book title, pages, year |
| all others | title, year, note |

Check your list for these known shortcomings:

- DOI, web address, arXiv identifier, and month are never printed.
- Editors are never printed, so the proceedings `isham1981a` appear with title and year alone.
- A thesis loses its university, and a report its institution.
- A name ending in an initial gets two full stops: `Einstein, A..`.
- A list of authors ending in `others` is printed as `and others`, not "et al.".
- In `alpha`, the label uses the first author only, and two works can receive the same label.
- In alphabetical order, a name beginning with an accented letter, such as Å, comes after Z.
- A journal abbreviation such as `\aap` is passed on as written, and LaTeX stops if your document does not define it. `zettel normalise --journals` replaces it by the journal's name.

## See what a document cites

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
...
```

The output is in the JSON format, a structured form of text.
`citations` lists each cited key once, in the order first cited, and includes those of the included files.
`bibdata` names the library, and `missingInputs` the included files that were not found.

## List the keys of a `.bbl`

```sh
zettel bbl-keys paper.bbl
```

```text
{
  "keys": [
    "schroedinger1926a",
    "einstein1905a",
    "axford1977a",
...
```

The keys come in the order of the list.
This also works with a `.bbl` written by BibTeX.

## Make a small library of the cited works

A co-author or a journal may want only the entries that the paper cites:

```sh
zettel cited paper.bbl refs.bib -o cited.bib
```

```text
warning[cli.absent]: the cited key "nobody1900a" is in no library
```

`cited.bib` holds the five works that were found, in the order of the `.bbl`; `finsler1918a`, which nothing cites, is left out.
Note that `cited` takes the `.bbl`, not the `.aux`, so the reference list must exist first.

## `biblatex` is not supported

If your document loads the `biblatex` package, these commands cannot help: its `.aux` and `.bbl` files are of another kind.
`zettel aux` says so.
`zettel bbl` may only report the less helpful `the operation takes at least one input, not 0`.

## If something goes wrong

| Message | Meaning and remedy |
| --- | --- |
| `cannot read paper` | Give the whole file name, `paper.aux` |
| `no library for \bibdata{...}` | The library is not beside the `.aux` file |
| `error[bbl.unknownStyle]` | Add `--style` with a style from the table (the style `ieeetr` of LaTeX is not among them) |
| `warning[bbl.absent]` | A key is in no library: check the spelling, including capitals |
| `warning[aux.missingInput]` | An included `.aux` file is missing, and so are its citations |
| `warning[bbl.empty]` | The document cites nothing |
| `the operation takes at least one input` | There is no `\bibliography` line in your document, or it uses `biblatex` |

If the library itself cannot be read, see [check a file](check.md).

Next: [every command and option](../reference/commands.md).
