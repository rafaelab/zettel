#!/bin/sh
set -eu
cd "$(dirname "$0")"
zettel=${ZETTEL:-zettel}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp paper.aux appendix.aux revtex.aux refs.bib "$tmp"
cd "$tmp"

run() {
	echo "\$ zettel $*"
	status=0
	"$zettel" "$@" || status=$?
	if [ "$status" -ne 0 ]; then echo "exit $status"; fi
}

run aux paper.aux
run bbl paper.aux
echo '$ cat paper.bbl'
cat paper.bbl
run bbl-keys paper.bbl
run cited paper.bbl refs.bib -o cited.bib
echo '$ cat cited.bib'
cat cited.bib
run bbl paper.aux --style alpha -o alpha.bbl
echo '$ cat alpha.bbl'
cat alpha.bbl
run bbl-keys alpha.bbl
run bbl revtex.aux -o -
run bbl revtex.aux --style revtex -o -
