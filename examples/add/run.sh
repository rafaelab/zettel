#!/bin/sh
set -eu
cd "$(dirname "$0")"

zettel() { "${ZETTEL:-zettel}" "$@"; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp library.bib "$tmp/refs.bib"
here=$PWD
cd "$tmp"

einstein=10.1002/andp.19053221004
schroedinger=10.1002/andp.19263840602

echo '## 1. A new work: what would be added'
zettel add refs.bib "$schroedinger"

echo '## 2. Add it'
zettel add refs.bib "$schroedinger" --in-place > report.txt
tail -n 1 report.txt
diff "$here/library.bib" refs.bib || true
cp refs.bib before.bib

echo '## 3. A work that the library has: what would be completed'
zettel add refs.bib "$einstein"

echo '## 4. Complete it, and take the volume of Crossref'
zettel add refs.bib "$einstein" --replace-field volume --in-place > report.txt
tail -n 1 report.txt
diff before.bib refs.bib || true

echo '## 5. The same again changes nothing'
zettel add refs.bib "$einstein" --in-place

echo '## 6. A preprint, by its arXiv number'
zettel add refs.bib https://arxiv.org/abs/hep-th/9711200
