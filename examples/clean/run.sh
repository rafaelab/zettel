#!/bin/sh
set -eu
cd "$(dirname "$0")"
zettel="${ZETTEL:-zettel}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp damaged.bib "$tmp"
cd "$tmp"

# Echoes the arguments, runs zettel, and prints the exit status.
run() {
	echo "\$ zettel $*"
	status=0
	"$zettel" "$@" 2>&1 || status=$?
	echo "exit $status"
	echo
}

run validate damaged.bib
run --diagnostics json validate damaged.bib
run validate --permissive damaged.bib

cp damaged.bib library.bib
run --diagnostics json normalise --permissive --in-place --months abbreviation library.bib
cmp library.bib damaged.bib && echo "library.bib is unchanged"
echo

# Repair by hand: add the missing comma and delete the repeated year.
sed -e 's/publisher = {Pergamon Press}$/publisher = {Pergamon Press},/' -e '/^  year = {1981},$/d' damaged.bib > library.bib
run validate library.bib
run normalise --in-place --months abbreviation --field-order --drop-empty --tex-accents library.bib
run normalise --in-place --allow-loss bibtex.lossFreeText --months abbreviation --field-order --drop-empty --tex-accents library.bib
echo "\$ cat library.bib"
cat library.bib
echo

# The other choice: accept what cannot be read.
cp damaged.bib lossy.bib
run normalise --permissive --in-place --allow-loss bibtex.lossFreeText,bibtex.syntax,model.duplicateField --months number lossy.bib
echo "\$ grep -c '^@' damaged.bib lossy.bib"
grep -c '^@' damaged.bib lossy.bib
