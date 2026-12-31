#!/bin/sh
set -eu
cd "$(dirname "$0")"

zettel() { "${ZETTEL:-zettel}" "$@"; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

einstein=10.1002/andp.19053221004
schroedinger=10.1002/andp.19263840602

echo '## 1. Fetch to standard output'
zettel fetch "$schroedinger"

echo '## 2. -o replaces the file'
cp library.bib "$tmp/einstein.bib"
grep '^@' "$tmp/einstein.bib"
zettel fetch "$einstein" -o "$tmp/einstein.bib"
cat "$tmp/einstein.bib"

echo '## 3. Asking DataCite for a DOI that it does not have'
status=0
zettel fetch --provider datacite "$schroedinger" || status=$?
echo "exit status $status"

echo '## 4. Merge both into the library'
zettel fetch "$schroedinger" -o "$tmp/schroedinger.bib"
zettel merge --policy error library.bib "$tmp/einstein.bib" "$tmp/schroedinger.bib" -o "$tmp/merged.bib"
grep '^@' "$tmp/merged.bib"

echo '## 5. Find duplicates'
zettel duplicates "$tmp/merged.bib"

echo '## 6. Combine without a preference'
status=0
zettel deduplicate --policy combine "$tmp/merged.bib" || status=$?
echo "exit status $status"

echo '## 7. Combine, preferring the library'
zettel deduplicate --policy combine --prefer first "$tmp/merged.bib" -o "$tmp/clean.bib"
cat "$tmp/clean.bib"

echo '## 8. Merge the same records again'
zettel merge --policy error "$tmp/clean.bib" "$tmp/einstein.bib" "$tmp/schroedinger.bib" -o "$tmp/again.bib"
grep '^@' "$tmp/again.bib"
