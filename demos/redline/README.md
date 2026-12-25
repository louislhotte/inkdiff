# redline

Compares two versions of a long document and writes the result as one HTML
page: the text with every insertion and deletion marked, an outline that says
where the changes are, and a map of the whole document.

![The two versions of H.R. 3935 compared](screenshots/overview.png)

The example is a bill of the 118th U.S. Congress, H.R. 3935, as introduced in
the House (773 pages in print) and as the House passed it six weeks later (928
pages), after committee markup and floor amendments. The two texts are 823 KB
and 991 KB. `inkdiff::diff` compares them in one call, in about 46 ms on an
Apple M4 Max, and finds 826 insertions and 696 deletions.

```sh
cd demos/redline
cargo run --release            # writes redline.html
open redline.html
```

To compare two documents of your own:

```sh
cargo run --release -- old.txt new.txt --title "Master services agreement" \
    --old-label "Draft of 3 March" --new-label "Signed version"
```

A document is plain text with one paragraph per line. A line that starts with
`#` is a heading, as in Markdown, and makes an entry in the outline.
Indentation, four spaces or a tab per level, nests a paragraph under the one
above it.

## What the page does

| | |
|---|---|
| ![A passage with only the changes shown](screenshots/changes-only.png) | ![The later version, in a dark theme](screenshots/after-dark.png) |

- **Redline, Before, After** show both versions with the changes marked, or
  either version as it read, line for line. Where a change split a line in
  two or joined two lines, the redline marks the break with a pilcrow.
- **Changes only** hides what did not change. A changed provision keeps the
  provisions it hangs from, so "(B) by striking..." still sits under its
  "(2) in subsection (c)...".
- The arrows, or `j` and `k`, step through the changes.
- The outline counts the paragraphs with insertions and with deletions under
  each heading. A heading that is new is underlined, one that is gone is struck.
- The strip on the right is the whole document. Deleted text is drawn to the
  left of its centre line and inserted text to the right. Click or drag to go
  there.

## How it works

`src/main.rs` calls `inkdiff::diff` on the two texts, whole. `src/paragraphs.rs`
cuts the edits at line breaks into paragraphs and says of each whether it is
unchanged, reworded, new or gone, and whether it begins a line in both
versions. A test reads both versions of the bill back from the paragraphs. The paragraphs are written as JSON into
`src/page.html`, which draws everything else in the browser. There is no
dependency other than inkdiff.

## The example data

`data/hr3935-introduced.txt` and `data/hr3935-engrossed.txt` are made from the
XML that the U.S. Government Publishing Office publishes on govinfo.gov, by
`data/fetch.sh` (which needs `curl` and `python3`). The XML states that it is
in the public domain, under 17 U.S.C. 105. The printed table of contents is
left out, because it repeats the headings.

## Limits

- Text that moved is shown as deleted in one place and inserted in another.
- Versions that were reorganised come out mostly as replaced. The same bill as
  passed by the House and as enacted has 21% of its text left in place, after
  the Senate reordered its titles; there the comparison takes about a second.
- When a heading and the section under it were both rewritten, the new heading
  can come out as a new paragraph of body text, not as a heading.
