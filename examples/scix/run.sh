#!/bin/sh
set -eu
cd "$(dirname "$0")"

zettel() { "${ZETTEL:-zettel}" "$@"; }

if [ -z "${SCIX_TOKEN:-}" ]; then
	echo 'Set SCIX_TOKEN to your SciX token first (see README.md).' >&2
	exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp library.bib "$tmp/refs.bib"
here=$PWD
cd "$tmp"

echo '## 1. A paper that the library has, by its bibcode'
zettel add refs.bib 1905AnP...322..891E

echo '## 2. Complete it, and take the volume of SciX, but keep the page range'
zettel add refs.bib 1905AnP...322..891E --replace-field volume --in-place > report.txt
tail -n 1 report.txt
diff "$here/library.bib" refs.bib || true

echo '## 3. A new paper, from the address of its page'
zettel add refs.bib 'https://scixplorer.org/abs/1926AnP...384..489S/abstract' --in-place
