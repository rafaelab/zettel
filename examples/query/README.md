# Organising a library: `sort`, `search`, `get`, and `keys`

`library.bib` holds six classic works: Einstein (1905), Finsler (1918), Schrödinger (1926), Ginzburg and Syrovatskii (1969), Axford, Leer, and Skadron (1977), and the Oxford quantum gravity proceedings (1981). All but Einstein's have been given ad-hoc citation keys, to show how `keys` tidies them. The task is to order the library, find things in it, and give it uniform keys.

`sh run.sh` runs every command below (set `ZETTEL` if `zettel` is not on your `PATH`); `expected.txt` holds its output. Here `grep` only shortens a BibTeX file to its entry headers.

## Sorting

`--by` takes `key` (the default), `type`, `year`, `author`, or a field name, most significant first.

```sh
zettel sort library.bib --by year --descending -o out.bib
grep '^@' out.bib
```

```text
@proceedings{oxford2,
@inproceedings{icrc1900a,
@book{Ginzburg:1969,
@article{wavemechanics,
@phdthesis{finsler-thesis,
@article{einstein1905a,
```

```sh
zettel sort library.bib --by author -o out.bib
grep '^@' out.bib
```

```text
@inproceedings{icrc1900a,
@article{einstein1905a,
@phdthesis{finsler-thesis,
@book{Ginzburg:1969,
@article{wavemechanics,
@proceedings{oxford2,
```

The proceedings have only an `editor`, so they sort as having no author, after everything else.

```sh
zettel sort library.bib --by type --by year -o out.bib
grep '^@' out.bib
```

```text
@article{einstein1905a,
@article{wavemechanics,
@book{Ginzburg:1969,
@inproceedings{icrc1900a,
@phdthesis{finsler-thesis,
@proceedings{oxford2,
```

## Searching

All conditions must hold. Case and diacritics are ignored unless `--case-sensitive` is given.

```sh
zettel search library.bib annalen quantisierung -o out.bib
grep '^@' out.bib
```

```text
@article{wavemechanics,
```

The source spells the name `Schr\"odinger`, yet plain `schrodinger` finds it.

```sh
zettel search library.bib --field author=schrodinger -o out.bib
grep '^@' out.bib
```

```text
@article{wavemechanics,
```

```sh
zettel search library.bib --field journal=physik --entry-type ARTICLE -o out.bib
grep '^@' out.bib
```

```text
@article{einstein1905a,
@article{wavemechanics,
```

With `--exact`, the text must equal the whole value or one whole name, so a surname alone would not match here.

```sh
zettel search library.bib --field 'editor=Roger Penrose' --exact -o out.bib
grep '^@' out.bib
```

```text
@proceedings{oxford2,
```

An empty result exits with status 0, so scripts must inspect the output rather than the status.

```sh
zettel search library.bib --case-sensitive --field author=schrodinger
echo "exit $?"
```

```text
exit 0
```

## Getting one entry

Use `--key` or `--position` (counting from 0), not both.

```sh
zettel get library.bib --key finsler-thesis
```

```bibtex
@phdthesis{finsler-thesis,
	author = {Finsler, Paul},
	title = {Über Kurven und Flächen in allgemeinen Räumen},
	type = {Dissertation},
	address = {Göttingen, Germany},
	school = {Universität Göttingen},
	year = {1918}
}
```

The output is not a verbatim copy of the input: TeX accents become Unicode letters. Add `--tex-accents` if your BibTeX engine needs them.

```sh
zettel get library.bib --key finsler-thesis --tex-accents
```

```bibtex
@phdthesis{finsler-thesis,
	author = {Finsler, Paul},
	title = {\"Uber Kurven und Fl{\"a}chen in allgemeinen R{\"a}umen},
	type = {Dissertation},
	address = {G{\"o}ttingen, Germany},
	school = {Universit{\"a}t G{\"o}ttingen},
	year = {1918}
}
```

```sh
zettel get library.bib --position 0 --to yaml
```

```yaml
schemaVersion: 1
entries:
- key: "einstein1905a"
  type: "article"
  fields:
    author:
    - family: "Einstein"
      given: "A."
    title: "Zur Elektrodynamik bewegter Körper"
    doi: "10.1002/andp.19053221004"
    number: "10"
    pages: "891–921"
    volume: "322"
    adsurl: "https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E"
    journal: "Annalen der Physik"
    month: "01"
    year: "1905"
```

Unlike searching, looking up a key is case-sensitive.

```sh
zettel get library.bib --key ginzburg:1969
echo "exit $?"
```

```text
error[get.notFound]: no entry has the key "ginzburg:1969"
exit 1
```

## Generating keys

A generated key is a name, a four-digit year, and a letter. The name is the first author's surname, without diacritics (`Schrödinger` gives `schrodinger`, not `schroedinger`). Without an author it is `entry`, even when there is an editor. (A `collaboration` field, not used here, takes precedence over the author.)

The default scope, `non-conforming`, re-keys only entries whose key does not already have the generated form. Each change is reported on standard error as "citations to X should now use Y".

```sh
zettel keys library.bib -o keyed.bib 2>log
cat log
grep '^@' keyed.bib
```

```text
info[cli.renamed]: citations to "wavemechanics" should now use "schrodinger1926a" (entry at position 1)
info[cli.renamed]: citations to "Ginzburg:1969" should now use "ginzburg1969a" (entry at position 2)
info[cli.renamed]: citations to "finsler-thesis" should now use "finsler1918a" (entry at position 4)
info[cli.renamed]: citations to "oxford2" should now use "entry1981a" (entry at position 5)
@article{einstein1905a,
@article{schrodinger1926a,
@book{ginzburg1969a,
@inproceedings{icrc1900a,
@phdthesis{finsler1918a,
@proceedings{entry1981a,
```

`zettel` does not edit your `.tex` files. Keep these messages: they record which new key replaced each old one. The pairs can be extracted from them.

```sh
sed -n 's/.*citations to "\(.*\)" should now use "\(.*\)" (entry.*/\1 -> \2/p' log
```

```text
wavemechanics -> schrodinger1926a
Ginzburg:1969 -> ginzburg1969a
finsler-thesis -> finsler1918a
oxford2 -> entry1981a
```

Running `keys` again changes nothing.

```sh
zettel keys keyed.bib -o again.bib
cmp keyed.bib again.bib && echo identical
```

```text
identical
```

`icrc1900a` was left alone above: only the *shape* of a key is checked, not whether it agrees with the author and year. `--scope all` regenerates every key.

```sh
zettel keys library.bib --scope all -o out.bib
grep '^@' out.bib
```

```text
info[cli.renamed]: citations to "wavemechanics" should now use "schrodinger1926a" (entry at position 1)
info[cli.renamed]: citations to "Ginzburg:1969" should now use "ginzburg1969a" (entry at position 2)
info[cli.renamed]: citations to "icrc1900a" should now use "axford1977a" (entry at position 3)
info[cli.renamed]: citations to "finsler-thesis" should now use "finsler1918a" (entry at position 4)
info[cli.renamed]: citations to "oxford2" should now use "entry1981a" (entry at position 5)
@article{einstein1905a,
@article{schrodinger1926a,
@book{ginzburg1969a,
@inproceedings{axford1977a,
@phdthesis{finsler1918a,
@proceedings{entry1981a,
```

`--position` picks individual entries (repeatable, overriding `--scope`). `--reserved` names a key already used elsewhere, for instance in another library.

```sh
zettel keys library.bib --position 4 --reserved finsler1918a -o out.bib
```

```text
info[cli.renamed]: citations to "finsler-thesis" should now use "finsler1918b" (entry at position 4)
```

`--forced-key` sets a key of your choice on exactly one entry, and refuses one that is taken.

```sh
zettel keys library.bib --position 5 --forced-key isham:qg2 -o out.bib
```

```text
info[cli.renamed]: citations to "oxford2" should now use "isham:qg2" (entry at position 5)
```

```sh
zettel keys library.bib --position 5 --forced-key einstein1905a -o no.bib
echo "exit $?"
```

```text
error[key.taken]: the key einstein1905a is in use
exit 1
```
