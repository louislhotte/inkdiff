#!/usr/bin/env python3
"""Turn a bill in the U.S. Congress bill.dtd XML, read from stdin, into text.

One paragraph per line. Titles, subtitles and sections become Markdown-style
headings, and nested provisions are indented four spaces per level. The
printed table of contents is left out: it repeats the headings.
"""
import sys
import xml.etree.ElementTree as ET

HEADINGS = {"division": 1, "title": 1, "subtitle": 2, "part": 2, "chapter": 2, "subchapter": 3, "subpart": 3}
PROVISIONS = {"subsection", "paragraph", "subparagraph", "clause", "subclause", "item", "subitem"}
OPEN, CLOSE, DASH = "“", "”", "—"


def inline(node):
    out = [node.text or ""]
    for child in node:
        inner = inline(child)
        out.append(OPEN + inner + CLOSE if child.tag == "quote" else inner)
        out.append(child.tail or "")
    return " ".join("".join(out).split())


def provision(node, depth, quoted, lines):
    """A numbered provision, or a heading of the law that a bill quotes."""
    enum = node.findtext("enum") or ""
    parts = ["\u00a7 " + enum if node.tag == "section" else enum]
    header, text = node.find("header"), node.find("text")
    if header is not None:
        parts.append(inline(header) + ("." + DASH if node.tag in PROVISIONS else ""))
    line = " ".join(part for part in parts if part)
    if text is not None:
        line += ("" if line.endswith(DASH) else " ") + inline(text)
    if line.strip():
        lines.append("    " * depth + (OPEN if quoted else "") + line.strip())
    walk(node, depth + 1, quoted, lines)


def walk(node, depth, quoted, lines):
    for child in node:
        tag = child.tag
        if tag in HEADINGS and not quoted:
            head = f"{tag.upper()} {child.findtext('enum') or ''}{DASH}{inline(child.find('header'))}"
            lines.append("#" * HEADINGS[tag] + " " + head)
            walk(child, 0, quoted, lines)
        elif tag == "section" and not quoted:
            lines.append(f"#### SEC. {child.findtext('enum') or ''} {inline(child.find('header'))}.")
            text = child.find("text")
            if text is not None:
                lines.append(inline(text))
            walk(child, 0, quoted, lines)
        elif tag in PROVISIONS or tag in HEADINGS or tag == "section":
            provision(child, depth, quoted, lines)
        elif tag == "quoted-block":
            start = len(lines)
            walk(child, depth, True, lines)
            if len(lines) > start:
                lines[-1] += CLOSE + (child.findtext("after-quoted-block") or "")
        elif tag == "continuation-text":
            lines.append("    " * max(depth - 1, 0) + (OPEN if quoted else "") + inline(child))
        elif tag not in ("enum", "header", "text", "toc", "after-quoted-block"):
            raise SystemExit(f"unhandled element <{tag}>")


root = ET.parse(sys.stdin.buffer).getroot()
lines = [inline(root.find("form/official-title"))]
walk(root.find("legis-body"), 0, False, lines)
sys.stdout.write("\n".join(line.rstrip() for line in lines) + "\n")
