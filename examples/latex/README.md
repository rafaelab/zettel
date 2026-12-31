# Using zettel with LaTeX

This example writes the reference list (the `.bbl` file) from the notes that LaTeX leaves in a `.aux` file, and extracts the cited entries from a library.
LaTeX is not needed to run it.

The files are:

- `paper.aux` and `appendix.aux`, **written by hand** for this example; the second is included by the first, and cites `nobody1900a`, a key that is deliberately in no library;
- `revtex.aux`, also written by hand, which asks for a style that `zettel` does not know;
- `refs.bib`, six classic works, of which `finsler1918a` is not cited.

To run all the steps on temporary copies, use the command below; `expected.txt` holds the output.
If `zettel` is not installed, give the absolute path of the program in `ZETTEL`.

```sh
sh run.sh
```

The explanation is in the guide: [use zettel with LaTeX](../../docs/book/src/tasks/latex.md).
