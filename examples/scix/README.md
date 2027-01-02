# Papers from SciX

[SciX](https://scixplorer.org), the successor of ADS, names each paper by a *bibcode*.
This example completes an entry of `library.bib`, and adds a second paper.

You need a free SciX account and its token, from <https://scixplorer.org/user/settings/token>:

```sh
export SCIX_TOKEN="paste-your-token-here"
sh run.sh
```

A token is a password: never put it in a file that you share or commit.

| Step | What it shows |
|---|---|
| 1 | A preview of what SciX would add to your entry, and where it disagrees with you |
| 2 | Taking one of its values (`volume`) and keeping another of yours (`pages`) |
| 3 | A new entry, from the address of a page |

Step 2 is the lesson: SciX gives only the first page, `891`, while your library has the range `891--921`.
zettel keeps what you have unless you name the field, so check each difference before replacing it.

The example **needs the network**.
The script works on a copy of the library; `expected.txt` holds the output recorded when it was written.
