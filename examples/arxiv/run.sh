#!/bin/sh
set -eu
cd "$(dirname "$0")"

zettel() { "${ZETTEL:-zettel}" "$@"; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
: > refs.bib

# arXiv asks for three seconds between requests.
pause() { sleep 3; }

echo '## 1. Look at a preprint by its number'
zettel add refs.bib hep-th/9711200

pause
echo '## 2. Add it, from the address of its page'
zettel add refs.bib https://arxiv.org/abs/hep-th/9711200 --in-place > report.txt
tail -n 1 report.txt
cat refs.bib

pause
echo '## 3. Asking again changes nothing'
zettel add refs.bib arXiv:hep-th/9711200 --in-place

echo '## 4. The article was published: complete the entry from its DOI'
zettel add refs.bib 10.1023/A:1026654312961 --in-place

pause
echo '## 5. A paper of a collaboration, as JSON for a program'
zettel add refs.bib 1207.7214 --json
