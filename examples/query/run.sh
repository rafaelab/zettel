#!/bin/sh
set -eu
cd "$(dirname "$0")"

z() { "${ZETTEL:-zettel}" "$@"; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The header line of each entry.
heads() { grep '^@' "$1"; }

echo '== sort by year, newest first'
z sort library.bib --by year --descending -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== sort by author'
z sort library.bib --by author -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== sort by type, then year'
z sort library.bib --by type --by year -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== search: two terms, both required'
z search library.bib annalen quantisierung -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== search: one field, diacritics ignored'
z search library.bib --field author=schrodinger -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== search: entry type and field'
z search library.bib --field journal=physik --entry-type ARTICLE -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== search: one whole name'
z search library.bib --field 'editor=Roger Penrose' --exact -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== search: nothing found is not an error'
status=0; z search library.bib --case-sensitive --field author=schrodinger || status=$?; echo "exit $status"

echo '== get by key'
z get library.bib --key finsler-thesis

echo '== get: keep TeX accents'
z get library.bib --key finsler-thesis --tex-accents

echo '== get by position, as YAML'
z get library.bib --position 0 --to yaml

echo '== get: keys are case-sensitive'
status=0; z get library.bib --key ginzburg:1969 || status=$?; echo "exit $status"

echo '== keys: non-conforming (default)'
z keys library.bib -o "$tmp/keyed.bib" 2>"$tmp/log"
cat "$tmp/log"
heads "$tmp/keyed.bib"

echo '== rename map'
sed -n 's/.*citations to "\(.*\)" should now use "\(.*\)" (entry.*/\1 -> \2/p' "$tmp/log"

echo '== keys: a second run renames nothing'
z keys "$tmp/keyed.bib" -o "$tmp/again.bib"
cmp "$tmp/keyed.bib" "$tmp/again.bib" && echo identical

echo '== keys: all'
z keys library.bib --scope all -o "$tmp/out.bib"
heads "$tmp/out.bib"

echo '== keys: one entry, avoiding a key used elsewhere'
z keys library.bib --position 4 --reserved finsler1918a -o "$tmp/out.bib"

echo '== keys: one entry, chosen key'
z keys library.bib --position 5 --forced-key isham:qg2 -o "$tmp/out.bib"

echo '== keys: a chosen key that is taken'
status=0; z keys library.bib --position 5 --forced-key einstein1905a -o "$tmp/no.bib" || status=$?; echo "exit $status"
