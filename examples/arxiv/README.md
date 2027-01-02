# Preprints from arXiv

This example follows one paper from preprint to published article, starting with an empty library.

| Step | What it shows |
|---|---|
| 1 | A preview: the entry that an arXiv number would give |
| 2 | Adding it, this time from the address of the paper's page |
| 3 | The same paper named a third way changes nothing: zettel recognises it |
| 4 | The DOI that arXiv gave leads to the journal version, which completes the same entry |
| 5 | `--json`, for scripts |

Look closely at step 4.
The entry gets the journal, volume, and pages, but keeps your author, title, and year where Crossref differs: the year 1997 is that of the preprint, and 1999 that of the journal.
Decide which you want to cite, and use `--replace-field year` if it is the journal's.
The entry type stays `misc`; change it to `article` by hand.

The example **needs the network**: it asks arXiv and Crossref, and waits between requests as arXiv asks.
`expected.txt` holds the output recorded when the example was written.

```sh
sh run.sh
```

If `zettel` is not installed, give the absolute path of the program in `ZETTEL`.
The explanation is in the guide: [preprints from arXiv](../../docs/book/src/tasks/add.md#preprints-from-arxiv).
