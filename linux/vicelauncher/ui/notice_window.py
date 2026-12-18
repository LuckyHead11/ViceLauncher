"""NoticeWindow: shown once — the workspace looks huge because it links the game's files."""

from __future__ import annotations

from typing import Callable, Optional

from gi.repository import GLib, Gtk

from .widgets import PrimaryButton, box, label, margins, style_window

SECONDS = 7

BODY = (
    "Each port is installed into its own folder beside your game. File managers and disk tools such as "
    "Files, Baobab or du will report that folder as taking as much space as the game itself — a few hundred "
    "gigabytes, sometimes close to a terabyte.\n\n"
    "That number is not real. The port's game files are <b>links</b> to the files your GTA VI install already "
    "has, so the same data is counted twice but stored once. Your drive does not lose that space, and deleting "
    "the port's folder does not free it either, because the game still owns it.\n\n"
    "Only the port's own files are new - usually a few hundred megabytes, plus a Proton prefix for Windows "
    "ports. The port's details card shows that real size once it is installed."
)


class NoticeWindow(Gtk.Window):
    def __init__(self, app: Gtk.Application, on_done: Optional[Callable[[], None]] = None) -> None:
        super().__init__(application=app, title="Before you start")
        style_window(self)
        self.set_default_size(560, -1)
        self.set_resizable(False)
        self._left = SECONDS
        self._accepted = False
        self._on_done = on_done

        root = margins(box(True, 0), 24, 28, 22, 28)
        head = box(False, 14)
        tri = label("▲", "warn-tri")
        tri.set_valign(Gtk.Align.START)
        head.append(tri)
        head.append(label("About the space this uses", "h-big", wrap=True))
        root.append(margins(head, bottom=14))

        body = label("", wrap=True, max_chars=70)
        body.set_markup(BODY)
        root.append(body)

        self.countdown = margins(label("", "meta"), top=16)
        root.append(self.countdown)
        self.accept = PrimaryButton("I understand", self._accept)
        self.accept.widget.set_halign(Gtk.Align.END)
        self.accept.button.set_size_request(170, -1)
        root.append(margins(self.accept.widget, top=10))
        self.set_child(root)

        self._update()
        self.connect("close-request", self._on_close)

    def _tick(self):
        return False

    def _update(self) -> None:
        self._left = 0
        self.accept.set_sensitive(True)
        self.accept.set_label("I understand")
        self.countdown.set_text("This is shown once. Close or press Escape to dismiss it.")
        self.accept.grab_focus()

    def _accept(self) -> None:
        self._accepted = True
        self.close()

    def _on_close(self, *_):
        if self._on_done is not None:
            cb, self._on_done = self._on_done, None
            GLib.idle_add(lambda: (cb(), False)[1])
        return False

    def force_accept(self) -> None:
        """Smoke tests only."""
        self._left = 0
        self._update()
        self._accept()
