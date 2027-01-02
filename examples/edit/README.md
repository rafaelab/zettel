# Renaming and removing entries

`library.bib` holds a conference volume under the key `OldProceedings`, a paper in it that points to it with `crossref`, and a book.

| Step | What it shows |
|---|---|
| 1 | A preview: nothing is written without `--in-place` |
| 2 | The new key, and the paper's `crossref` following it |
| 3 | zettel refuses to remove a volume that a paper refers to, with exit status 1 |
| 4 | Removing both: comments and the other entry stay as they were |

The script works on a copy. Run it with `sh run.sh`; set `ZETTEL` if `zettel` is not on your `PATH`.
Its output is in `expected.txt`.

The explanation is in the guide: [sort, search, and rename keys](../../docs/book/src/tasks/organise.md).
