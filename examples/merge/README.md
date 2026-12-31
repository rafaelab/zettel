# Merging libraries and removing duplicates

This example joins your library, `mine.bib`, with a colleague's, `theirs.bib`, and then finds and removes the works that are there twice.

The works are classics.
The differences between the two copies are **artificial**, introduced for this example:

| Work | `mine.bib` | `theirs.bib` |
| --- | --- | --- |
| Einstein (1905) | key `andp`, no `adsurl` or `month` | key `Einstein:1905`, no `number`, `pages`, or `volume` |
| Schrödinger (1926) | absent | key `andp`, the same as Einstein's in `mine.bib` |
| Ginzburg and Syrovatskii (1969) | with `adsurl` | same key, title in capitals, with `file` and `groups` |
| Axford, Leer, and Skadron (1977) | key `axford1977a`, no `pages` or `series` | key `Axford:1977`, no `volume` |

To run all the steps, use the command below; `expected.txt` holds the output.
If `zettel` is not installed, give the path of the program in `ZETTEL`.

```sh
sh run.sh
```

The explanation is in the guide: [merge files and remove duplicates](../../docs/book/src/tasks/merge.md).
