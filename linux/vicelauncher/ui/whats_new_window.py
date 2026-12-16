"""What's new: release notes for an automatic update, or for a port that just updated."""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

from ..services.pending_notes import PendingNotes
from . import markdown_view
from .widgets import PrimaryButton, box, button, fit_to_screen, label, margins, open_uri, scrolled, style_window


class WhatsNewWindow(Gtk.Window):
    def __init__(self, parent: Optional[Gtk.Window], notes: PendingNotes, *,
                 title: Optional[str] = None, eyebrow: str = "UPDATED AUTOMATICALLY",
                 subtitle: Optional[str] = None) -> None:
        heading = title or f"What's new in ViceLauncher {notes.tag.lstrip('vV')}"
        super().__init__(title=heading)
        style_window(self)
        if parent is not None:
            self.set_transient_for(parent)
            self.set_application(parent.get_application())
        fit_to_screen(self, 780, 680)
        self.set_default_size(760, 640)
        self.notes = notes

        root = margins(box(True, 0), 26, 30, 16, 30)
        if eyebrow:
            root.append(label(eyebrow, "h2"))
        root.append(margins(label(heading, "h1", wrap=True), top=8 if eyebrow else 0))
        sub = subtitle if subtitle is not None else (notes.name or "This copy updated itself. Here is what changed.")
        if sub:
            root.append(margins(label(sub, "meta", wrap=True), top=6, bottom=12))

        document = markdown_view.view(notes.notes or "No release notes were published.")
        scroller = scrolled(document)
        scroller.set_vexpand(True)
        root.append(scroller)

        footer = box(False, 8)
        footer.set_halign(Gtk.Align.END)
        if notes.url:
            footer.append(button("Release page", "ghost", self._release))
        done = PrimaryButton("Got it", self.close)
        footer.append(done.widget)
        root.append(margins(footer, top=12))
        self.set_child(root)

    def _release(self) -> None:
        if self.notes.url:
            open_uri(self, self.notes.url)
