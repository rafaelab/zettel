# Your first five minutes

The quickest way to trust a new tool is to try it on a file that you cannot damage.
Here you take a small example file, look at it, check it, search it, and save a tidied copy.
It assumes that you have [installed zettel](install.md).

## 1. Make a practice folder

The source code that you downloaded comes with a few example files, which list well-known works of physics.
Copy one of them into a new folder, under the name `refs.bib`.

```sh
mkdir ~/zettel-practice
cp ~/Zettel/examples/merge/mine.bib ~/zettel-practice/refs.bib
cd ~/zettel-practice
```

The first line makes the folder, the second copies the file into it, and the third moves the terminal there.

## 2. Look at the file

`cat` shows the contents of a file. It is a tool of your system, not part of zettel.

```sh
cat refs.bib
```

```text
@Article{andp,
  author  = {Einstein, A.},
  title   = {Zur Elektrodynamik bewegter K\"orper},
  doi     = {10.1002/andp.19053221004},
  number  = {10},
  pages   = {891--921},
  volume  = {322},
  journal = {Annalen der Physik},
  year    = {1905},
}

@Book{ginzburg1969a,
...
```

There are three records, called *entries*: an article, a book, and a paper in conference proceedings.

## 3. Check it

A zettel command has the program's name, then what to do, then the file.
`validate` means "check".

```sh
zettel validate refs.bib
```

```text
{
  "valid": true
}
```

The file is sound.
The braces and quotation marks are only the form of the answer, which other programs can also read.

## 4. Find a work

```sh
zettel search refs.bib shock
```

```text
@inproceedings{axford1977a,
	author = {Axford, W. I. and Leer, E. and Skadron, G.},
	booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
	title = {The acceleration of cosmic rays by shock waves},
	volume = {11},
	year = {1977}
}
```

zettel shows every entry that contains your word, ignoring capitals and accents, so `korper` finds *Körper*.
If nothing matches, it shows nothing at all.

If you know the short name of an entry (its *key*, the word after the first brace), ask for it directly:

```sh
zettel get refs.bib --key andp
```

```text
@article{andp,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	journal = {Annalen der Physik},
	year = {1905}
}
```

A word that begins with `--`, such as `--key`, is an *option*: it adjusts what a command does.

Notice that `K\"orper` has become `Körper`.
zettel writes accented letters as such.
If your LaTeX setup needs the old spelling, add the option `--tex-accents`.

## 5. Save a sorted copy

So far everything has appeared on the screen, and `refs.bib` is as it was.
To keep a result, add `-o` (for *output*) and the name of a new file.
This command sorts the entries by author:

```sh
zettel sort refs.bib --by author -o sorted.bib
```

It prints nothing, which means that it worked.
Axford now comes first, then Einstein, then Ginzburg.

## 6. Tidy it

`normalise` tidies a file.
With `--field-order`, it puts the details inside each entry in a fixed order, so that all your entries look alike.

```sh
zettel normalise sorted.bib --field-order -o tidy.bib
```

```text
info[normalise.fieldOrder]: fields are reordered (entry axford1977a)
info[normalise.fieldOrder]: fields are reordered (entry andp)
info[normalise.fieldOrder]: fields are reordered (entry ginzburg1969a)
```

These lines are *messages*: zettel tells you what it did.
`info` marks a message that needs no action.
Messages are never written into your files.

Now look at the result.

```sh
cat tidy.bib
```

```text
@inproceedings{axford1977a,
	author = {Axford, W. I. and Leer, E. and Skadron, G.},
	title = {The acceleration of cosmic rays by shock waves},
	booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
	year = {1977},
	volume = {11}
}

@article{andp,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	journal = {Annalen der Physik},
	year = {1905},
	volume = {322},
	number = {10},
	pages = {891--921},
	doi = {10.1002/andp.19053221004}
}

...
```

Your folder now holds three files: the original `refs.bib`, and the copies `sorted.bib` and `tidy.bib`.

## Now with your own file

Copy your bibliography into the practice folder first, and work on the copy.
Start with `zettel validate`.
A file that has been edited by hand for years may well have faults, and [Check a file](../tasks/check.md) explains how to read the report.

## If something goes wrong

| Message | Meaning and remedy |
|---|---|
| `cannot read refs.bib: No such file or directory` | the terminal is in another folder, or the name is misspelt: `ls` lists the files where you are |
| `refusing to overwrite the input` | you gave the same name before and after `-o`: choose a new name |
| `no entry has the key` | the key is misspelt; capitals count |
| `unrecognized subcommand` | the word after zettel must say what to do, as in `zettel validate refs.bib` |

Each command explains itself: try `zettel sort --help`.

Next: [Entries, fields, and keys](../ideas/entries.md).
