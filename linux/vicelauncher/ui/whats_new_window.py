"""What's new: the notes of the release an automatic update installed, shown once."""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

from ..services.pending_notes import PendingNotes
from . import markdown_view
from .widgets import PrimaryButton, box, button, fit_to_screen, label, margins, open_uri, scrolled, style_window


class WhatsNewWindow(Gtk.Window):
    def __init__(self, parent: Optional[Gtk.Window], notes: PendingNotes) -> None:
        super().__init__(title="What's new")
        style_window(self)
        if parent is not None:
            self.set_transient_for(parent)
            self.set_application(parent.get_application())
        fit_to_screen(self, 780, 680)
        self.set_default_size(760, 640)
        self.notes = notes

        root = margins(box(True, 0), 26, 30, 16, 30)
        root.append(label("UPDATED AUTOMATICALLY", "h2"))
        root.append(margins(label(f"What's new in ViceLauncher {notes.tag.lstrip('vV')}", "h1", wrap=True), top=8))
        subtitle = notes.name or "This copy updated itself. Here is what changed."
        root.append(margins(label(subtitle, "meta", wrap=True), top=6, bottom=12))

        document = markdown_view.view(notes.notes or "No release notes were published.")
        scroller = scrolled(document)
        scroller.set_vexpand(True)
        root.append(scroller)

        footer = box(False, 8)
        footer.set_halign(Gtk.Align.END)
        footer.append(button("Release page", "ghost", self._release))
        done = PrimaryButton("Got it", self.close)
        footer.append(done.widget)
        root.append(margins(footer, top=12))
        self.set_child(root)

    def _release(self) -> None:
        if self.notes.url:
            open_uri(self, self.notes.url)
