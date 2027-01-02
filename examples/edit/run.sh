#!/bin/sh
set -eu
cd "$(dirname "$0")"

zettel() { "${ZETTEL:-zettel}" "$@"; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp library.bib "$tmp/refs.bib"
cd "$tmp"

echo '## 1. What renaming would change'
zettel rename refs.bib OldProceedings icrc1977

echo '## 2. Rename'
zettel rename refs.bib OldProceedings icrc1977 --in-place
grep -e '^@' -e crossref refs.bib

echo '## 3. The book of a paper cannot be removed alone'
status=0
zettel remove refs.bib icrc1977 || status=$?
echo "exit status $status"

echo '## 4. Remove both'
zettel remove refs.bib icrc1977 axford1977a --in-place
cat refs.bib
