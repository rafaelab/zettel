# Cleaning a damaged library

This example shows how to find the damage in a bibliography, repair it without losing an entry, and tidy the result.
It uses `validate` and `normalise`, and the chapters [check a file](../../docs/book/src/tasks/check.md) and [tidy a file](../../docs/book/src/tasks/tidy.md) explain each step.

## Files

- `damaged.bib`: six classic works.
- `run.sh`: the commands of the example.
- `expected.txt`: what `run.sh` prints.

`damaged.bib` was **damaged artificially** for this example:

- the comma after `publisher` is missing in `ginzburg1969a`;
- `year` is repeated in `isham1981a`;
- the months of the two articles are written `1` and `"January"`;
- empty `note` and `issn` fields were added;
- `year` was moved to the top of `einstein1905a`.

## How to run it

```sh
cd examples/clean
sh run.sh
```

The script uses the `zettel` that your terminal finds; to use another one, set `ZETTEL` to its full path.
It works on copies in a temporary folder, so `damaged.bib` stays as it is.
It repairs the two faults with `sed`, a program that edits text, where you would use your editor.
It also shows what happens when you accept the loss instead of repairing: the entry `ginzburg1969a` is gone for good.
