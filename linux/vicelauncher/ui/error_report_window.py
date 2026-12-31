"""ErrorReportWindow: the details of a failure, and (only when it may be ours) a prefilled GitHub issue."""

from __future__ import annotations

import urllib.parse
from typing import Callable, List, Optional, Tuple

from gi.repository import Gtk

from .. import VERSION
from ..model import Effort, Settings
from ..services import app_updater, diagnostics, error_reporter
from .app_update_window import AppUpdateWindow
from .widgets import (PrimaryButton, _present_dialog, background, box, button, copy_text, fit_to_screen, label,
                      margins, open_uri, scrolled, style_window, text_view)

REPO = "LuckyHead11/ViceLauncher"


class ErrorReportWindow(Gtk.Window):
    def __init__(self, parent: Optional[Gtk.Window], title: str, body: str, subtitle: str,
                 offer_issue: bool = True, external_url: Optional[str] = None,
                 header: str = "Something went wrong", settings: Optional[Settings] = None,
                 effort: Optional[Effort] = None, port_report_url: Optional[str] = None,
                 fixes: Optional[List[Tuple[str, Callable[[], None]]]] = None) -> None:
        super().__init__(title="Report a problem" if offer_issue else header)
        style_window(self)
        if parent is not None:
            self.set_transient_for(parent)
            self.set_application(parent.get_application())
        self.set_modal(True)
        self.set_default_size(680, 560)
        self._title = title
        self._body = body
        self._external = None if offer_issue else external_url
        self._port_report_url = port_report_url
        self._settings = settings
        self._effort = effort

        root = margins(box(True, 0), 22, 24, 18, 24)
        root.append(label(header, "h-big", wrap=True))
        root.append(margins(label(subtitle, "meta", wrap=True), top=6, bottom=14))
        root.append(margins(label("WHAT WOULD BE SENT" if offer_issue else "DETAILS", "h2"), bottom=8))

        tv = text_view("notes", wrap=True)
        tv.get_buffer().set_text(body)
        sw = scrolled(tv, h=False)
        sw.set_vexpand(True)
        sw.add_css_class("logframe")
        root.append(sw)

        if offer_issue:
            root.append(margins(label(
                "Your user name, game folder and ports folder are replaced with placeholders. GitHub opens in your "
                "browser so you can read and edit it before submitting.", "meta", wrap=True), top=10))

        self.status = margins(label("", "meta"), top=8)
        root.append(self.status)

        tools = box(False, 8)
        margins(tools, top=10)
        for text, run in (fixes or []):
            # button() calls its handler with no arguments; the loop variables bind as defaults.
            def act(action=run, button_text=text):
                try:
                    action()
                    self.status.set_text(button_text + ": started. Follow the prompt, then press Check again.")
                except Exception as ex:  # noqa: BLE001
                    self.status.set_text(f"{button_text}: {ex}")
            tools.append(button(text, "secondary", act))
        tools.append(button("Search existing issues", "ghost", self._search))
        if settings is not None:
            tools.append(button("Save diagnostics zip", "ghost", self._save_diagnostics))
        root.append(tools)

        row = box(False, 8)
        row.set_halign(Gtk.Align.END)
        margins(row, top=12)
        row.append(button("Close", "ghost", self.close))
        row.append(button("Copy details", "secondary", self._copy))
        if port_report_url:
            here = button("File it here", "ghost", self._port_report)
            here.set_tooltip_text("Open the launcher's port-crash form with the exit code, log and your PC "
                                  "already in it")
            row.append(here)
        self.issue = PrimaryButton("Open GitHub issue" if offer_issue else "Open port page", self._issue)
        if not offer_issue and not external_url:
            self.issue.set_visible(False)
        row.append(self.issue.widget)
        root.append(row)
        self.set_child(root)

    def _issue(self) -> None:
        if self._external is not None:
            open_uri(self, self._external)
            return
        self.issue.set_sensitive(False)
        self.status.set_text("Checking for a newer version first\u2026")
        background(app_updater.latest, self._issue_checked, lambda _ex: self._send_issue())

    def _issue_checked(self, release) -> None:
        if release is None:
            self._send_issue()
            return
        self.status.set_text("")
        self._prompt_update(release)

    def _send_issue(self) -> None:
        open_uri(self, error_reporter.issue_url(self._title, self._body))
        self.status.set_text("Opened in your browser. Review it, then submit.")
        self.issue.set_sensitive(False)

    def _prompt_update(self, release) -> None:
        win = Gtk.Window(application=self.get_application(), title="Update available")
        win.set_transient_for(self)
        win.set_modal(True)
        style_window(win)
        fit_to_screen(win, 520, 280)
        answered = False

        def answer(choice: str) -> None:
            nonlocal answered
            if answered:
                return
            answered = True
            win.close()
            if choice == "update":
                self.issue.set_sensitive(True)
                self.status.set_text("Update ViceLauncher first, then send the issue again if it still happens.")
                AppUpdateWindow(self, release).present()
            elif choice == "send":
                self._send_issue()
            else:
                self.issue.set_sensitive(True)
                self.status.set_text("Not sent. Update first, then try again if the issue still happens.")

        root = margins(box(True, 12), 22, 24, 20, 24)
        win.set_child(root)
        root.append(label(f"ViceLauncher {release.tag} is available", "h1", wrap=True))
        root.append(label(
            f"You are using ViceLauncher {VERSION}. This issue may already be fixed in the newer version "
            "\u2014 update first, then try again if it still happens.", "meta", wrap=True))
        row = box(False, 8)
        row.set_halign(Gtk.Align.END)
        row.append(button("Cancel", "ghost", lambda: answer("cancel")))
        row.append(button("Send anyway", "secondary", lambda: answer("send")))
        upd = button("Update first", "primary", lambda: answer("update"))
        row.append(upd)
        root.append(row)

        def closed(*_args):
            if answered:
                return False
            answer("cancel")
            return True

        win.connect("close-request", closed)
        _present_dialog(win, self)
        upd.grab_focus()

    def _port_report(self) -> None:
        """The form arrives with the exit code and log filled in, never "No response"."""
        if not self._port_report_url:
            return
        open_uri(self, self._port_report_url)
        self.status.set_text("Opened the port-crash form with the exit code and log filled in.")

    def _search(self) -> None:
        """Search the tracker's issues for this failure before filing another one."""
        first = next((line for line in (self._body or "").splitlines() if line.strip()), self._title)
        query = urllib.parse.quote(" ".join(first.split()[:8]))
        open_uri(self, f"https://github.com/{REPO}/issues?q=is%3Aissue+{query}")
        self.status.set_text("Opened the issue search in your browser.")

    def _save_diagnostics(self) -> None:
        if self._settings is None:
            return
        try:
            path = diagnostics.save(self._settings, self._effort, self._body,
                                    {"report-title.txt": self._title})
            self.status.set_text("Diagnostics saved to " + path)
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not save diagnostics: " + str(ex))

    def _copy(self) -> None:
        self.status.set_text("Details copied." if copy_text(self, self._body) else "Could not copy.")
