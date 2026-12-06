"""AppUpdateWindow: release notes for a newer ViceLauncher. On Linux it never self-installs: it opens the
release page, and for a git checkout shows (and copies) the one command that updates it."""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

from .. import VERSION
from ..services import app_updater
from .widgets import PrimaryButton, background, box, button, copy_text, label, margins, open_uri, scrolled, style_window, text_view


class AppUpdateWindow(Gtk.Window):
    def __init__(self, parent: Optional[Gtk.Window], release: app_updater.AppRelease) -> None:
        super().__init__(title="Update ViceLauncher")
        style_window(self)
        if parent is not None:
            self.set_transient_for(parent)
            self.set_application(parent.get_application())
        self.set_modal(True)
        self.set_default_size(600, 520)
        self.release = release
        self.updated = False

        root = margins(box(True, 0), 22, 24, 18, 24)
        root.append(label(f"ViceLauncher {release.tag} is available", "h-big", wrap=True))
        root.append(margins(label(f"You have {VERSION} · {release.name or release.tag}", "meta"), top=4, bottom=14))
        root.append(margins(label("WHAT CHANGED", "h2"), bottom=8))
        tv = text_view("notes", wrap=True)
        tv.get_buffer().set_text(release.notes.strip() or "No release notes were published.")
        sw = scrolled(tv)
        sw.set_vexpand(True)
        sw.add_css_class("logframe")
        root.append(sw)

        hint = app_updater.update_hint()
        self.hint = hint
        kind = app_updater.install_kind()
        lead = {
            "appimage": "This AppImage updates itself:" if app_updater.can_self_update()
                        else "This AppImage sits in a folder you cannot write to:",
            "source": "This build updates from its source folder:",
            "package": "This copy came from a system package:",
            "archive": "This build updates from a new archive:",
        }[kind]
        root.append(margins(label(lead, "meta", wrap=True), top=12))
        root.append(margins(label(hint, "mono" if kind == "source" else "meta", wrap=True, selectable=True), top=4))

        self.status = margins(label(release.asset_name or "", "meta"), top=8)
        root.append(self.status)

        row = box(False, 8)
        row.set_halign(Gtk.Align.END)
        margins(row, top=12)
        row.append(button("Later", "ghost", self.close))
        if kind == "source":
            row.append(button("Copy command", "secondary", self._copy))
        if app_updater.can_self_update():
            self.install = PrimaryButton("Install update", self._install)
            row.append(self.install.widget)
        else:
            self.open = PrimaryButton("Open release page", self._open)
            row.append(self.open.widget)
        root.append(row)
        self.set_child(root)

    def _install(self) -> None:
        self.install.button.set_sensitive(False)
        self.status.set_text("Downloading the new AppImage and checking its SHA-256…")
        background(lambda: app_updater.install_appimage(self.release), self._installed)

    def _installed(self, result) -> None:
        ok, message = result if isinstance(result, tuple) and len(result) == 2 else (False, "update failed")
        if ok:
            self.updated = True
            self.install.set_label("Installed · restart to use it")
            self.status.set_text("Installed and checked against its SHA-256. It takes effect next time you open "
                                 "ViceLauncher.")
        else:
            self.install.button.set_sensitive(True)
            self.status.set_text("Could not update: " + message)

    def _copy(self) -> None:
        self.status.set_text("Command copied. Run it, then restart ViceLauncher." if copy_text(self, self.hint)
                             else "Could not copy.")

    def _open(self) -> None:
        open_uri(self, self.release.html_url)
        self.status.set_text("Opened the release page in your browser.")
