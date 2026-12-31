# Converting between BibTeX, JSON, and YAML

This example takes a bibliography from BibTeX to JSON, to YAML, and back, and shows a conversion that `zettel` refuses because something would be lost.
It uses `convert`, and the chapter [change the format](../../docs/book/src/tasks/convert.md) explains each step.

## Files

- `refs.bib`: two classic works.
- `preamble.bib`: a third one.
- `run.sh`: the commands of the example.
- `expected.txt`: what `run.sh` prints.

The entries are classic works, but parts of the files are artificial: the shortcut `@string{annphys = ...}` in both files, the `@preamble` in `preamble.bib`, and the line of free text in `refs.bib` were added for this example.

## How to run it

```sh
cd examples/convert
sh run.sh
```

The script uses the `zettel` that your terminal finds; to use another one, set `ZETTEL` to its full path.
The files it writes go to a temporary folder, which it removes at the end.
