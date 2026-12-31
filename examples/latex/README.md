# The LaTeX workflow: from `.aux` to `.bbl` and back

`zettel` can stand in for the BibTeX step of a LaTeX build: it reads the `.aux` file that LaTeX writes, and writes the `.bbl` file that LaTeX reads. It can also list and extract what a `.bbl` cites. LaTeX is not needed here, since the `.aux` files are written by hand.

## Inputs

`paper.aux` cites three works, names a style and a library, and includes `appendix.aux`:

```latex
\relax
\citation{schroedinger1926a}
\citation{einstein1905a,axford1977a}
\bibstyle{unsrt}
\bibdata{refs}
\@input{appendix.aux}
```

`appendix.aux` cites one of them again, two more, and `nobody1900a`, a deliberately missing key:

```latex
\relax
\citation{einstein1905a}
\citation{ginzburg1969a,isham1981a}
\citation{nobody1900a}
```

The library `refs.bib` holds six classic works: the five cited ones and Finsler's thesis (`finsler1918a`), which nothing cites.

Run `sh run.sh` for all the steps below. It works on copies in a temporary directory. Set `ZETTEL` to the path of the binary if it is not on `PATH`. Warnings go to standard error.

## 1. See what the document cites: `aux`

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
      "axford1977a",
      "ginzburg1969a",
      "isham1981a",
      "nobody1900a"
    ],
    "citeAll": null,
    "missingInputs": []
  }
}
```

Citations from `\@input` files are merged in, each key once, in the order first cited.

## 2. Write the bibliography: `bbl`

```sh
zettel bbl paper.aux
```

```text
warning[bbl.absent]: no entry has this key (entry nobody1900a)
```

```sh
cat paper.bbl
```

```latex
\begin{thebibliography}{6}

\bibitem{schroedinger1926a}
Schr\"odinger, E.. Quantisierung als Eigenwertproblem. \emph{Annalen der Physik}, 384(6):489--527, 1926.

\bibitem{einstein1905a}
Einstein, A.. Zur Elektrodynamik bewegter K\"orper. \emph{Annalen der Physik}, 322(10):891--921, 1905.

\bibitem{axford1977a}
Axford, W. I. and Leer, E. and Skadron, G.. The acceleration of cosmic rays by shock waves. In \emph{Proceedings of the 15th International Cosmic Ray Conference}, pp. 132--137, 1977.

\bibitem{ginzburg1969a}
Ginzburg, V. L. and Syrovatskii, S. I.. \emph{The origin of cosmic rays}. Pergamon Press, 1969.

\bibitem{isham1981a}
Quantum gravity 2: a second Oxford symposium. 1981.

\bibitem{nobody1900a}
Absent entry for nobody1900a.

\end{thebibliography}
```

Without `--style` (or with `--style auto`), the `\bibstyle` of the `.aux` file is used, here `unsrt`: citation order.

**Pitfalls.**

- The `plain`-family layouts are minimal. `isham1981a` is a `@proceedings` with editors but no author, and only its title and year are printed. Check such items, or use `--style full`, which prints every field.
- A name that ends in an initial gets a second full stop: `Einstein, A..`. This is in the output as it stands.
- Without `-o`, `bbl` writes `paper.bbl` beside `paper.aux`, replacing any `.bbl` already there. Use `-o -` for standard output.
- A missing entry is only a warning: the exit status is 0 and the item reads `Absent entry for ...`. Read the warnings.
- `\bibdata{refs}` is looked up beside the `.aux` file as `refs.json`, `refs.yaml`, `refs.yml`, then `refs.bib`; only the first that exists is read. A leftover `refs.json` therefore hides `refs.bib`.
- Keep the included `.aux` files with the main one. If one is absent, `zettel` warns (`aux.missingInput`) and exits 0, without its citations.

## 3. Choose another style: `--style`

```sh
zettel bbl paper.aux --style alpha -o alpha.bbl
```

```text
warning[bbl.absent]: no entry has this key (entry nobody1900a)
```

```sh
cat alpha.bbl
```

```latex
\begin{thebibliography}{6}

\bibitem[isham1981a]{isham1981a}
Quantum gravity 2: a second Oxford symposium. 1981.

\bibitem[Axf77]{axford1977a}
Axford, W. I. and Leer, E. and Skadron, G.. The acceleration of cosmic rays by shock waves. In \emph{Proceedings of the 15th International Cosmic Ray Conference}, pp. 132--137, 1977.

\bibitem[Ein05]{einstein1905a}
Einstein, A.. Zur Elektrodynamik bewegter K\"orper. \emph{Annalen der Physik}, 322(10):891--921, 1905.

\bibitem[Gin69]{ginzburg1969a}
Ginzburg, V. L. and Syrovatskii, S. I.. \emph{The origin of cosmic rays}. Pergamon Press, 1969.

\bibitem[Sch26]{schroedinger1926a}
Schr\"odinger, E.. Quantisierung als Eigenwertproblem. \emph{Annalen der Physik}, 384(6):489--527, 1926.

\bibitem[nobody1900a]{nobody1900a}
Absent entry for nobody1900a.

\end{thebibliography}
```

The entries are now sorted by author and labelled with three letters and two digits. `isham1981a` has no author, so it sorts first and is labelled with its key. The absent entry goes last, also labelled with its key.

The known styles are `abntex2-alpha`, `abntex2-num`, `alpha`, `full`, `ieeestr`, `jhep`, `plain`, `revtex`, and `unsrt`. These are `zettel`'s own simple layouts, not reproductions of the BibTeX `.bst` files of the same names: `revtex`, `jhep`, `ieeestr`, and `unsrt` give the same text. Note also that `plain` sorts by author, and that `full` prints every field as `name: value`.

A class may name a style that `zettel` does not know, such as `apsrev4-2` in `revtex.aux`. That is an error, unless you override it:

```sh
zettel bbl revtex.aux -o -
```

```text
error[bbl.unknownStyle]: unknown style "apsrev4-2"; the styles are abntex2-alpha, abntex2-num, alpha, full, ieeestr, jhep, plain, revtex, unsrt
exit 1
```

```sh
zettel bbl revtex.aux --style revtex -o -
```

```latex
\begin{thebibliography}{1}

\bibitem{einstein1905a}
Einstein, A.. Zur Elektrodynamik bewegter K\"orper. \emph{Annalen der Physik}, 322(10):891--921, 1905.

\end{thebibliography}
```

An unknown name given to `--style` itself is a usage error, with exit status 2.

## 4. List the keys of a `.bbl`: `bbl-keys`

```sh
zettel bbl-keys paper.bbl
```

```json
{
  "keys": [
    "schroedinger1926a",
    "einstein1905a",
    "axford1977a",
    "ginzburg1969a",
    "isham1981a",
    "nobody1900a"
  ]
}
```

The keys come in the order of the `.bbl`, so of the style, not necessarily of citation:

```sh
zettel bbl-keys alpha.bbl
```

```json
{
  "keys": [
    "isham1981a",
    "axford1977a",
    "einstein1905a",
    "ginzburg1969a",
    "schroedinger1926a",
    "nobody1900a"
  ]
}
```

## 5. Extract the cited entries: `cited`

This gives a small library to send to a co-author or a journal.

```sh
zettel cited paper.bbl refs.bib -o cited.bib
```

```text
warning[cli.absent]: the cited key "nobody1900a" is in no library
```

```sh
cat cited.bib
```

```bibtex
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

@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = {Annalen der Physik},
	month = {01},
	year = {1905}
}

@inproceedings{axford1977a,
	author = {Axford, W. I. and Leer, E. and Skadron, G.},
	booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
	title = {The acceleration of cosmic rays by shock waves},
	pages = {132--137},
	series = {International Cosmic Ray Conference},
	volume = {11},
	adsurl = {http://adsabs.harvard.edu/abs/1977ICRC...11..132A},
	year = {1977}
}

@book{ginzburg1969a,
	author = {Ginzburg, V. L. and Syrovatskii, S. I.},
	title = {The origin of cosmic rays},
	publisher = {Pergamon Press},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1969ocr..book.....G},
	file = {ginzburg1969a.pdf},
	groups = {Books},
	year = {1969}
}

@proceedings{isham1981a,
	title = {Quantum gravity 2: a second Oxford symposium},
	editor = {Isham, C. J. and Penrose, Roger and Sciama, Dennis William},
	isbn = {9780198519522},
	organization = {Clarendon Press},
	publisher = {Oxford University Press},
	series = {Oxford science publications},
	url = {https://cds.cern.ch/record/99451},
	address = {Oxford},
	booktitle = {Quantum gravity 2: a second Oxford symposium},
	lccn = {lc83174840},
	year = {1981}
}
```

`finsler1918a` is left out. `nobody1900a` is skipped with a warning, and the exit status is still 0. The TeX accents of `refs.bib` are written as Unicode letters; `--tex-accents` writes TeX accents instead.

**Pitfall.** `cited` takes a `.bbl`, not an `.aux` file, so run `bbl` (or LaTeX with BibTeX) first. The entries follow the order of the `.bbl`. A `.bbl` written by `biblatex` is not supported.
