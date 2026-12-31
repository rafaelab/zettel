# Organising a library

This example puts a bibliography in order, finds entries in it, and gives them uniform citation keys.
It uses `sort`, `search`, `get`, and `keys`, and the chapter [sort, search, and rename keys](../../docs/book/src/tasks/organise.md) explains each step.

## Files

- `library.bib`: six classic works, by Einstein (1905), Finsler (1918), Schrödinger (1926), Ginzburg and Syrovatskii (1969), Axford, Leer, and Skadron (1977), and the Oxford quantum gravity proceedings (1981).
- `run.sh`: the commands of the example.
- `expected.txt`: what `run.sh` prints.

All entries except Einstein's were **given untidy citation keys on purpose**, to show what `keys` does with them.
In particular, `icrc1900a` has the shape of a uniform key although its name and year are wrong.

## How to run it

```sh
cd examples/query
sh run.sh
```

The script uses the `zettel` that your terminal finds; to use another one, set `ZETTEL` to its full path.
The files it writes go to a temporary folder, which it removes at the end.
To keep the output short, it often shows only the first line of each entry.
