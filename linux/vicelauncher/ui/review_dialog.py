"""ReviewDialog: one review — a verdict, two optional numbers, and what went wrong.

No free text: there is nothing to moderate, and nothing that could identify anyone.
"""

from __future__ import annotations

import re
import threading
from typing import Callable, Optional

from gi.repository import GLib, Gtk

from ..services import board, system_info
from .widgets import PrimaryButton, box, button, check, label, margins, segmented, style_window

VERDICTS = ["Broken", "Poor", "Playable", "Good", "Great"]
# What these ports actually do: they run, but badly. Taken from their own issue trackers.
ISSUES = [
    ("crash", "Crashes"), ("fps", "Very low fps"), ("stutter", "Stutter"),
    ("black", "Black screen"), ("missing", "Missing faces"), ("stretched", "Stretched shapes"),
    ("lighting", "Lighting"), ("audio", "Audio"), ("controller", "Controller"),
    ("loading", "Stuck loading"),
]

# How far the build got, in the trackers' own words.
STAGES = ["Menu only", "Prologue", "In-game", "Missions"]
STAGE_IDS = ["menu", "prologue", "ingame", "mission"]


class ReviewDialog(Gtk.Window):
    def __init__(self, app: Gtk.Application, settings, port_id: str, port_name: str,
                 build: Optional[str], on_done: Optional[Callable[[bool], None]] = None):
        super().__init__(application=app, title="How did it run?")
        style_window(self)
        self.set_default_size(620, -1)
        self.set_resizable(True)

        self._settings = settings
        self._port_id = port_id
        self._build_ref = build
        self._on_done = on_done
        self._verdict = None      # nothing is chosen for the person
        self._stage = None
        self._checks: dict[str, Gtk.CheckButton] = {}

        root = margins(box(True, 0), 24, 28, 22, 28)
        root.append(label("How did it run?", "h-big"))
        root.append(margins(label(f"{port_name} · {port_id}", "meta"), top=6))

        root.append(margins(label("How it ran", "h-small"), top=20, bottom=8))
        root.append(segmented(VERDICTS, -1, self._choose))

        root.append(margins(label("How far it got", "h-small"), top=18, bottom=8))
        root.append(segmented(STAGES, -1, self._choose_stage))

        numbers = box(False, 16)
        self.fps = self._entry(numbers, "Frames per second (optional)", 4)
        self.resolution = self._entry(numbers, "Resolution (optional)", 20)
        root.append(margins(numbers, top=18))

        root.append(margins(label("What went wrong (optional)", "h-small"), top=18, bottom=6))
        issues = Gtk.FlowBox()
        issues.set_selection_mode(Gtk.SelectionMode.NONE)
        issues.set_min_children_per_line(1)
        issues.set_max_children_per_line(3)
        issues.set_homogeneous(False)
        issues.set_column_spacing(14)
        issues.set_row_spacing(6)
        for key, text in ISSUES:
            widget = check(text, False)
            self._checks[key] = widget
            issues.append(widget)
        root.append(issues)

        rig = system_info.detect()
        root.append(margins(label(
            f"This review is public, and shows the machine it ran on: {rig.cpu} · {rig.ram_gb} GB RAM · "
            f"{rig.gpu_name}. It carries no name and no address, and you can write another for this port "
            "tomorrow.", "meta", wrap=True), top=18))

        self.message = margins(label("", "warn", wrap=True), top=12)
        self.message.set_visible(False)
        root.append(self.message)

        row = box(False, 8)
        row.set_halign(Gtk.Align.END)
        row.append(button("Cancel", "ghost", self.close))
        self.send = PrimaryButton("Send review", self._send)
        self.send.widget.set_size_request(150, -1)
        row.append(self.send.widget)
        root.append(margins(row, top=18))

        self.set_child(root)

    def _entry(self, parent: Gtk.Box, caption: str, width: int) -> Gtk.Entry:
        column = box(True, 5)
        column.append(label(caption, "meta"))
        entry = Gtk.Entry()
        entry.set_max_width_chars(width)
        entry.set_hexpand(True)
        try:
            entry.update_property([Gtk.AccessibleProperty.LABEL], [caption.split(" (")[0]])
        except Exception:  # noqa: BLE001
            pass
        column.append(entry)
        parent.append(column)
        return entry

    def _choose(self, index: int) -> None:
        self._verdict = index

    def _choose_stage(self, index: int) -> None:
        self._stage = STAGE_IDS[index] if 0 <= index < len(STAGE_IDS) else None

    def _send(self) -> None:
        if self._verdict is None:
            self._show("Pick how it ran first.")
            return

        fps_text = (self.fps.get_text() or "").strip()
        fps = None
        if fps_text:
            if not fps_text.isdigit() or not 1 <= int(fps_text) <= 2000:
                self._show("Frames per second should be a number between 1 and 2000, or left empty.")
                return
            fps = int(fps_text)

        issues = [key for key, widget in self._checks.items() if widget.get_active()]
        resolution = (self.resolution.get_text() or "").strip() or None
        if resolution is not None and not re.fullmatch(r"\d{3,5}x\d{3,5}", resolution):
            self._show("Resolution should look like 1920x1080, or be left empty.")
            return

        self.send.set_sensitive(False)
        self.send.set_label("Sending…")

        def work():
            ok, message = board.review(self._settings, self._port_id, self._verdict + 1,
                                       self._stage, fps, resolution, issues, self._build_ref)
            GLib.idle_add(lambda: (self._done(ok, message), False)[1])

        threading.Thread(target=work, name="board-review", daemon=True).start()

    def _done(self, ok: bool, message: str) -> None:
        if ok:
            if self._on_done is not None:
                self._on_done(True)
            self.close()
            return
        self.send.set_sensitive(True)
        self.send.set_label("Send review")
        self._show(message)

    def _show(self, message: str) -> None:
        self.message.set_text(message)
        self.message.set_visible(True)
