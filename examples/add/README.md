# Adding publications to a library

This example adds one new work to `library.bib`, and completes the entry of another that the library already has.

`library.bib` holds two classic works, with a comment, an `@string` abbreviation, and a layout that must survive.
Einstein's 1905 paper is there under the key `einstein1905a`, without its publisher and issue, and with the volume of the series.
Schrödinger's 1926 paper is not there.

The script works on a copy.
It shows each change before making it, prints the lines that differ, and repeats one command to show that nothing changes the second time.
The last step previews a preprint, by its arXiv number.

The example **needs the network**: it asks Crossref and arXiv.
The file `expected.txt` holds the output recorded when the example was written; the providers' data may have changed since.

To run all the steps, use the command below.
If `zettel` is not installed, give the absolute path of the program in `ZETTEL`.

```sh
sh run.sh
```

The explanation is in the guide: [add a publication to your library](../../docs/book/src/tasks/add.md).
