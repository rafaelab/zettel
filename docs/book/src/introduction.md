# What zettel is for

If you write papers with LaTeX, you probably keep a file, ending in `.bib`, that lists the works you cite.
This is a *bibliography file*: plain text, with one record for each work, such as this one.

```bibtex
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
```

You cite the work by its short name, here `andp`, and LaTeX builds the reference list from the details.
The format is called *BibTeX*, after the program that first read it.

## The problem

A bibliography file grows over years.
You paste records from journal pages and databases, and you take some from your co-authors.
Sooner or later a comma goes missing, the same paper appears twice under two names, or months are written in three different ways.
Such faults are tedious to find by eye, and repairing them by hand is a good way to create new ones.

**zettel** is a program that does these chores for you.

| You want to... | Chapter |
|---|---|
| find out whether a file is all right | [Check a file](tasks/check.md) |
| give it a uniform appearance | [Tidy a file](tasks/tidy.md) |
| turn it into another format | [Change the format](tasks/convert.md) |
| put it in order, find a work, or make uniform citation names | [Sort, search, and rename keys](tasks/organise.md) |
| join two files and remove works that appear twice | [Merge files and remove duplicates](tasks/merge.md) |
| get the details of a work from its DOI (the permanent identifier that publishers assign) | [Get an entry from a DOI](tasks/fetch.md) |
| build the reference list of a LaTeX document | [Use zettel with LaTeX](tasks/latex.md) |

## How you use it

zettel has no window and no buttons.
You use it in a *terminal*, the application in which you type a line of text, press Return, and read the answer.
The line you type is a *command*. This one asks whether the file `refs.bib` is all right:

```sh
zettel validate refs.bib
```

By default, zettel shows its result on the screen and leaves your file as it was.
It changes a file, or writes a new one, when you ask it to.
There are exceptions and traps, and they are collected in [Why zettel sometimes refuses](ideas/safety.md).

## What zettel does not do

It helps to know this before you install anything.

- It is not a reference manager: it does not store PDF files, and it has no list that you browse with the mouse, nor a plug-in for word processors.
- It does not search the internet for a paper by its title or author. It can only retrieve a work whose DOI, arXiv number, or bibcode you already have.
- It does not read other formats, such as RIS or EndNote files. It reads and writes BibTeX, JSON, and YAML, which are described in [BibTeX, JSON, and YAML](ideas/formats.md).
- It does not replace LaTeX. It can write the reference list in a [handful of styles](tasks/latex.md), not in every style that a journal may ask for.
- It does not know whether your details are true. A wrong year that looks like a year passes every check.

zettel is young (version 0.1.1), and so far it has been tried only on macOS.
Keep a copy of any file you care about.

## What this book assumes

You can open a terminal, even if you do so with some hesitation.
You do not need to know how to program.
zettel is written in a programming language called Rust, but the only trace of it you will meet is one tool that you need [during installation](start/install.md).

You may have come across Zettel.jl. That is a different package, for the Julia language, on which zettel is modelled.
You do not need it.

## How to read this book

Read the first two parts in order. They are short.

1. **Getting started**: install zettel, then spend five minutes with it on a small file.
2. **Three ideas to know**: what a bibliography file is made of, which formats there are, and why zettel sometimes says no.
3. **How to do things**: one chapter for each chore. Go straight to the one you need.
4. **Look it up**: every command, message, and file layout, for reference.
5. **For programmers**: only if you want to use zettel inside a program of your own.

Next: [Installing zettel](start/install.md).
