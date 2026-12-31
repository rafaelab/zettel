#!/bin/sh
set -eu
cd "$(dirname "$0")"
zettel="${ZETTEL:-zettel}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo '## BibTeX to BibTeX (reformat)'
"$zettel" convert refs.bib

echo '## BibTeX to JSON'
"$zettel" convert refs.bib -o "$tmp/refs.json"
cat "$tmp/refs.json"

echo '## JSON to YAML'
"$zettel" convert "$tmp/refs.json" -o "$tmp/refs.yaml"
cat "$tmp/refs.yaml"

echo '## YAML to BibTeX with TeX accents'
"$zettel" convert "$tmp/refs.yaml" --to bib --tex-accents

echo '## Standard input needs --from'
"$zettel" convert - --from bib --to bib --macros expand < preamble.bib

echo '## zetteljl2 profile: blocked'
status=0
"$zettel" convert preamble.bib --profile zetteljl2 -o "$tmp/old.json" || status=$?
echo "exit $status"
if [ ! -e "$tmp/old.json" ]; then echo 'no output file written'; fi

echo '## Accepting only one of the two losses is not enough'
status=0
"$zettel" convert preamble.bib --to json --profile zetteljl2 \
	--allow-loss convert.lossMacros || status=$?
echo "exit $status"

echo '## Accepting both'
"$zettel" convert preamble.bib --profile zetteljl2 -o "$tmp/old.json" \
	--allow-loss convert.lossMacros,convert.lossPreambles
cat "$tmp/old.json"

echo '## --macros expand makes the macro loss intentional'
"$zettel" convert refs.bib --to yaml --profile zetteljl2 --macros expand
