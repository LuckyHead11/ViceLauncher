"""Draw the release notes' markdown as GTK widgets."""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

from ..services import markdown
from .widgets import box, divider, label, margins, open_uri


def _markup(text: str, *classes: str, wrap: bool = True) -> Gtk.Label:
    lbl = Gtk.Label()
    lbl.set_use_markup(True)
    lbl.set_markup(markdown.inline(text))
    lbl.set_wrap(wrap)
    lbl.set_xalign(0.0)
    for css in classes:
        lbl.add_css_class(css)
    lbl.connect("activate-link", _on_link)
    return lbl


def _on_link(lbl: Gtk.Label, uri: str) -> bool:
    open_uri(lbl.get_root(), uri)
    return True


def _table(text: str) -> Gtk.Widget:
    rows = [line.split("\t") for line in text.split("\n") if line]
    columns = max((len(r) for r in rows), default=0)
    grid = Gtk.Grid()
    grid.set_column_spacing(18)
    grid.set_row_spacing(6)
    grid.set_hexpand(True)
    for r, cells in enumerate(rows):
        for c, value in enumerate(cells):
            cell = _markup(value, "semibold") if r == 0 else _markup(value)
            if r == 0:
                cell.add_css_class("muted")
                cell.add_css_class("tiny")
            cell.set_hexpand(c == columns - 1)
            grid.attach(cell, c, r, 1, 1)
    frame = box(True, 0, "logframe")
    frame.append(margins(grid, 10, 10, 10, 10))
    return frame


def _row(marker: str, text: str, marker_classes: tuple) -> Gtk.Widget:
    row = box(False, 0)
    mark = label(marker, *marker_classes)
    mark.set_size_request(20, -1)
    mark.set_valign(Gtk.Align.START)
    row.append(mark)
    body = _markup(text)
    body.set_hexpand(True)
    row.append(body)
    return row


def _render(block: markdown.Block, first: bool) -> Optional[Gtk.Widget]:
    top = 0 if first else 16
    if block.kind == "rule":
        return margins(divider(), top=14, bottom=14)
    if block.kind == "h1":
        return margins(_markup(block.text, "h1"), top=top, bottom=8)
    if block.kind == "h2":
        return margins(_markup(block.text, "h-big"), top=max(top, 22), bottom=6)
    if block.kind == "h3":
        return margins(_markup(block.text, "semibold"), top=max(top, 18), bottom=5)
    if block.kind == "quote":
        row = box(False, 0)
        bar = label("|", "accent-text")
        bar.set_size_request(14, -1)
        bar.set_valign(Gtk.Align.START)
        row.append(bar)
        body = _markup(block.text, "muted")
        body.set_hexpand(True)
        row.append(body)
        return margins(row, bottom=10)
    if block.kind == "code":
        lbl = label(block.text, "mono", wrap=True)
        frame = box(True, 0, "logframe")
        frame.append(margins(lbl, 10, 10, 10, 10))
        return margins(frame, bottom=12)
    if block.kind == "table":
        return margins(_table(block.text), bottom=14)
    if block.kind == "bullet":
        return margins(_row("•", block.text, ("accent-text",)), bottom=6)
    if block.kind == "number":
        return margins(_row("%d." % block.number, block.text, ("mono", "muted")), bottom=6)
    return margins(_markup(block.text), bottom=10)


def view(markdown_text: str) -> Gtk.Widget:
    root = box(True, 0)
    root.set_hexpand(True)
    for index, block in enumerate(markdown.parse(markdown_text)):
        widget = _render(block, index == 0)
        if widget is not None:
            root.append(widget)
    return root
