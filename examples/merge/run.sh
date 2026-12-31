#!/bin/sh
set -eu
cd "$(dirname "$0")"
zettel=${ZETTEL:-zettel}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Show only the entry headers and a few telling fields.
summary() { grep -E '^@|^[[:space:]](title|pages|file|adsurl) ' "$1"; }

echo '## merge --policy error'
status=0; "$zettel" merge --policy error mine.bib theirs.bib || status=$?
echo "exit $status"

for policy in keep-first keep-last rename; do
    echo "## merge --policy $policy"
    "$zettel" merge --policy "$policy" mine.bib theirs.bib -o "$tmp/$policy.bib"
    summary "$tmp/$policy.bib"
done

echo '## merge --policy combine'
status=0; "$zettel" merge --policy combine mine.bib theirs.bib || status=$?
echo "exit $status"

echo '## merge --policy combine --prefer first'
status=0; "$zettel" merge --policy combine --prefer first mine.bib theirs.bib || status=$?
echo "exit $status"

# The two copies of one work can be combined: take them out first.
"$zettel" get --key ginzburg1969a mine.bib -o "$tmp/ours.bib"
"$zettel" get --key ginzburg1969a theirs.bib -o "$tmp/other.bib"
for side in first last; do
    echo "## merge --policy combine --prefer $side (ginzburg1969a only)"
    "$zettel" merge --policy combine --prefer "$side" "$tmp/ours.bib" "$tmp/other.bib" -o "$tmp/$side.bib"
    summary "$tmp/$side.bib"
done

echo '## duplicates'
"$zettel" duplicates "$tmp/rename.bib"

echo '## deduplicate --policy error'
status=0; "$zettel" deduplicate --policy error "$tmp/rename.bib" || status=$?
echo "exit $status"

echo '## deduplicate --policy combine'
status=0; "$zettel" deduplicate --policy combine "$tmp/rename.bib" || status=$?
echo "exit $status"

echo '## deduplicate --policy combine --prefer first --removed'
"$zettel" deduplicate --policy combine --prefer first "$tmp/rename.bib" \
    -o "$tmp/clean.bib" --removed "$tmp/removed.json"
cat "$tmp/clean.bib"
echo '## removed.json'
cat "$tmp/removed.json"
