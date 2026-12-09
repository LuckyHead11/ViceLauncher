"""The markdown subset the release notes use, parsed without GTK so it can be tested headless."""

from __future__ import annotations

import html
import re
from dataclasses import dataclass
from typing import List

_HEADING = re.compile(r"^(#{1,6})\s+(.*)$")
_BULLET = re.compile(r"^\s*[-*+]\s+(.*)$")
_NUMBERED = re.compile(r"^\s*(\d+)[.)]\s+(.*)$")
_QUOTE = re.compile(r"^>\s?(.*)$")
_TABLE_RULE = re.compile(r"^[\s|:-]+$")

_BOLD = re.compile(r"\*\*(.+?)\*\*")
_CODE = re.compile(r"`([^`]+)`")
_LINK = re.compile(r"\[([^\]]+)\]\(([^)]+)\)")
_ITALIC = re.compile(r"(?<!\*)\*([^*]+)\*(?!\*)")


@dataclass
class Block:
    kind: str
    text: str
    number: int = 0


def parse(markdown: str) -> List[Block]:
    blocks: List[Block] = []
    if not markdown or not markdown.strip():
        return blocks

    lines = markdown.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    code: List[str] = []
    in_code = False
    last = -1
    blank = True

    def flush_code() -> None:
        if code:
            blocks.append(Block("code", "\n".join(code)))
            code.clear()

    for raw in lines:
        line = raw.rstrip()
        trimmed = line.lstrip()

        if trimmed.startswith("```"):
            if in_code:
                flush_code()
                in_code = False
            else:
                in_code = True
                code.clear()
            blank = False
            continue
        if in_code:
            code.append(line)
            continue
        if not trimmed:
            blank = True
            continue

        # The release notes open with a small HTML header (logo, links); draw its text, not tags.
        if _HTML_TAG.search(trimmed):
            cleaned = _clean_html(trimmed)
            if not cleaned:
                blank = True
                continue
            line = cleaned
            trimmed = cleaned

        if len(trimmed) >= 3 and not trimmed.lstrip("-*_"):
            blocks.append(Block("rule", ""))
            last = -1
            blank = False
            continue

        heading = _HEADING.match(trimmed)
        if heading:
            blocks.append(Block("h%d" % min(len(heading.group(1)), 3), heading.group(2).strip()))
            last = len(blocks) - 1
            blank = False
            continue

        bullet = _BULLET.match(line)
        if bullet:
            blocks.append(Block("bullet", bullet.group(1).strip()))
            last = len(blocks) - 1
            blank = False
            continue

        numbered = _NUMBERED.match(line)
        if numbered:
            blocks.append(Block("number", numbered.group(2).strip(), int(numbered.group(1))))
            last = len(blocks) - 1
            blank = False
            continue

        quote = _QUOTE.match(trimmed)
        if quote:
            blocks.append(Block("quote", quote.group(1).strip()))
            last = len(blocks) - 1
            blank = False
            continue

        if trimmed.startswith("|") and trimmed.endswith("|"):
            if _TABLE_RULE.match(trimmed):
                blank = False
                continue
            row = "\t".join(cell.strip() for cell in trimmed.strip("|").split("|"))
            if last >= 0 and blocks[last].kind == "table":
                blocks[last].text += "\n" + row
            else:
                blocks.append(Block("table", row))
                last = len(blocks) - 1
            blank = False
            continue

        # A wrapped line belongs to the block above it; only a blank line starts a new one.
        if not blank and last >= 0 and blocks[last].kind in ("p", "bullet", "number", "quote"):
            blocks[last].text += " " + trimmed.strip()
            continue

        blocks.append(Block("p", trimmed.strip()))
        last = len(blocks) - 1
        blank = False

    if in_code:
        flush_code()
    return blocks


_HTML_LINK = re.compile(r'<a\s+[^>]*href="([^"]+)"[^>]*>(.*?)</a>', re.I)
_HTML_STRONG = re.compile(r"<strong>(.*?)</strong>", re.I)
_HTML_IMG = re.compile(r"<img[^>]*>", re.I)
_HTML_BR = re.compile(r"<br\s*/?>", re.I)
_HTML_P = re.compile(r"</?p[^>]*>", re.I)
_HTML_TAG = re.compile(r"<[^>]+>", re.I)


def _clean_html(line: str) -> str:
    """The notes' small HTML header (logo, links) turned into markdown text."""
    text = _HTML_LINK.sub(lambda m: "[%s](%s)" % (m.group(2), m.group(1)), line)
    text = _HTML_STRONG.sub(r"**\1**", text)
    text = _HTML_IMG.sub("", text)
    text = _HTML_BR.sub(" ", text)
    text = _HTML_P.sub("", text)
    text = _HTML_TAG.sub("", text)
    return text.strip()


def inline(text: str) -> str:
    """Pango markup for one line: escaped first, so the notes cannot inject markup."""
    text = html.escape(text, quote=False)
    text = _CODE.sub(r"<tt>\1</tt>", text)
    text = _LINK.sub(lambda m: '<a href="%s">%s</a>' % (m.group(2), m.group(1)), text)
    text = _BOLD.sub(r"<b>\1</b>", text)
    text = _ITALIC.sub(r"<i>\1</i>", text)
    return text
