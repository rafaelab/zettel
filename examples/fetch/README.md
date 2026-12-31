# Fetching entries by DOI and adding them to a library

This example retrieves two records by their DOI, adds them to `library.bib`, and removes the one work that the library already had.

`library.bib` holds three classic works, under the keys `einstein1905a`, `ginzburg1969a`, and `axford1977a`.
The two DOIs are those of Einstein's 1905 paper, which is in the library, and of Schrödinger's 1926 paper, which is not.

The example **needs the network**: it sends these DOIs to Crossref and to DataCite.
The file `expected.txt` holds the output recorded when the example was written; the providers' data may have changed since.

To run all the steps, use the command below.
If `zettel` is not installed, give the absolute path of the program in `ZETTEL`.

```sh
sh run.sh
```

The explanation is in the guide: [get an entry from a DOI](../../docs/book/src/tasks/fetch.md).
