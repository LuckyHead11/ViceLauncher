"""RuntimeWindow: the Linux twin of the Windows runtime packs window.

Lists the tools an install can need, checks the ones installed on this PC, and gives each missing
one either its installer or the project's own download page.
"""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

from ..model import Settings
from ..services import setup_check, toolchain
from ..services.cancel import CancelToken
from .widgets import background, box, button, fit_to_screen, label, margins, open_uri, scrolled, style_window, ui

PROTON_GUIDE = ("https://github.com/ValveSoftware/Proton/wiki/"
                "Using-a-Non-Steam-Game-or-Application-with-Proton")
STREAMLINE_URL = "https://github.com/NVIDIA-RTX/Streamline/releases/latest"
AGILITY_URL = "https://devblogs.microsoft.com/directx/directx12agility/"

LINKS = {"proton": PROTON_GUIDE, "streamline": STREAMLINE_URL, "agility": AGILITY_URL}
LINK_LABELS = {"proton": "Open the Proton guide", "streamline": "Open NVIDIA's releases",
               "agility": "Open Microsoft's page"}


class RuntimeWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, protons: Optional[list] = None) -> None:
        super().__init__(title="Runtime packs")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 680, 620)
        self.settings = settings
        self.protons = protons

        outer = box(True, 0)
        head = margins(box(True, 0), 24, 24, 0, 24)
        head.append(label("Runtime packs", "h-big"))
        head.append(margins(label(
            "The runtimes and tools a port can need. Installed ones are checked here; the per-port "
            "downloads are the project's own, opened where the project publishes them.",
            "meta", "small", wrap=True), top=4))
        outer.append(head)

        self.rows = box(True, 10)
        self.rows.set_margin_top(14)
        self.rows.set_margin_bottom(14)
        self.rows.set_margin_start(24)
        self.rows.set_margin_end(24)
        self.rows.set_valign(Gtk.Align.START)
        sw = scrolled(self.rows)
        sw.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sw.set_vexpand(True)
        outer.append(sw)

        foot = box(False, 12, "footer")
        self.status = label("", "meta", "small", ellipsize=True)
        self.status.set_hexpand(True)
        foot.append(self.status)
        close = button("Close", "secondary", self.close)
        close.set_size_request(80, -1)
        foot.append(close)
        outer.append(foot)
        self.set_child(outer)
        self.fill()

    def fill(self) -> list:
        child = self.rows.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.rows.remove(child)
            child = nxt
        items = setup_check.runtime_packs(self.settings, self.protons)
        for row in items:
            self.rows.append(self._row(*row))
        return items

    def _row(self, name: str, ok: bool, detail: str, action: Optional[str], per_port: bool) -> Gtk.Widget:
        row = box(False, 10)
        row.set_valign(Gtk.Align.START)
        mark = label("✓" if ok else ("↗" if per_port else "—"),
                     "success-text" if ok else ("meta" if per_port else "warn-text"))
        mark.set_size_request(16, -1)
        mark.set_valign(Gtk.Align.START)
        row.append(mark)

        text = box(True, 0)
        text.set_hexpand(True)
        text.append(label(name, "semibold"))
        text.append(margins(label(detail, "meta", "small", wrap=True), top=2))
        row.append(text)

        if ok:
            action_button = button("Installed", "ghost")
            action_button.set_sensitive(False)
        elif per_port or action in LINKS:
            action_button = button(LINK_LABELS.get(action or "", "Open"), "secondary",
                                   lambda a=action: self._open(a))
        else:
            action_button = button("Install", "secondary")
            action_button.connect("clicked",
                                  lambda b, n=name, a=action: self._install(b, n, a))
        action_button.set_valign(Gtk.Align.START)
        action_button.set_size_request(80, -1)
        row.append(action_button)
        return row

    def _open(self, action: Optional[str]) -> None:
        uri = LINKS.get(action or "")
        if not uri:
            return
        open_uri(self, uri)
        self.status.set_text("Opened in your browser.")

    def _install(self, btn: Gtk.Button, name: str, action: Optional[str]) -> None:
        token = CancelToken()
        btn.set_sensitive(False)
        btn.set_label("Working…")
        self.status.set_text("Installing " + name + "…")

        def log(line: str) -> None:
            if line:
                ui(self.status.set_text, line)

        def work():
            if action == "git":
                return toolchain.ensure_git(log, token)
            if action == "rust":
                return toolchain.ensure_rust(log, token)
            if action == "mingw":
                return toolchain.ensure_mingw(log, token)
            if action == "cc":
                return toolchain.ensure_host_compiler(log, token)
            raise RuntimeError("No automatic installer for " + name + ".")

        def done(_result) -> None:
            items = self.fill()
            ok = any(row[1] for row in items if row[0] == name)
            self.status.set_text(name + (" is installed." if ok
                                         else " is still not installed; see the message above."))

        def failed(ex: Exception) -> None:
            self.fill()
            self.status.set_text(name + ": " + str(ex))

        background(work, done, failed)
