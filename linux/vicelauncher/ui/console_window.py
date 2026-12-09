"""ConsoleWindow: the running port's output on the left, live CPU/RAM/GPU/VRAM graphs on the right."""

from __future__ import annotations

import math
import re
import time
from typing import Callable, Optional

from gi.repository import GLib, Gtk

from ..services import debug_log
from ..services.system_monitor import SystemMonitor
from . import theme
from .chart import ChartSurface
from .widgets import (PrimaryButton, box, button, confirm, fit_to_screen, label, margins, scrolled, style_window, text_view)

ANSI = re.compile(r"\x1B\[[0-9;?]*[A-Za-z]")


def _strokes() -> dict:
    p = theme.palette()
    return {"fps": p["accent"], "cpu": p["chart1"], "ram": p["chart2"], "gpu": p["chart3"],
            "vram": p["chart4"]}


class ConsoleWindow(Gtk.Window):
    def __init__(self, app: Gtk.Application, port_name: str, vram_total_gb: float, ram_total_gb: float,
                 stop: Callable[[], None]) -> None:
        super().__init__(application=app, title=f"{port_name} · console")
        style_window(self)
        fit_to_screen(self, 1180, 640)
        # A spectator window: it must not take the focus from the game when it appears.
        # GTK4 removed set_focus_on_map, so guard it instead of crashing the console.
        if hasattr(self, "set_focus_on_map"):
            self.set_focus_on_map(False)
        # B/Back must not open a close prompt the pad cannot answer; Stop is the pad's way out.
        self.pad_close_guard = True
        self._prompting = False
        self._stop = stop
        self._ram_total = ram_total_gb
        self._started = time.monotonic()
        self._ended: Optional[float] = None
        self._finished = False
        self._pending: list = []
        self._graphs_visible = True
        self._recorder = None
        self._monitor = SystemMonitor(vram_total_gb)

        root = box(True)
        self.set_child(root)

        # header
        head = box(False, 12, "consolehead")
        titles = box(True, 2)
        titles.set_hexpand(True)
        self.name_label = label(port_name, "h-big")
        self.elapsed = label("console · 00:00 elapsed · live", "meta", "small")
        titles.append(self.name_label)
        titles.append(self.elapsed)
        head.append(titles)
        self.graphs_button = button("Hide graphs", "ghost", self._toggle_graphs)
        head.append(self.graphs_button)
        self.stop_button = PrimaryButton("Stop", self._stop_clicked)
        head.append(self.stop_button.widget)
        root.append(head)

        # body
        body = box(False)
        body.set_vexpand(True)
        self.text = text_view("console")
        self.buffer = self.text.get_buffer()
        self.scroller = scrolled(self.text, h=True)
        self.scroller.set_hexpand(True)
        body.append(self.scroller)

        self.graphs = box(True, 0, "graphs")
        self.graphs.set_size_request(330, -1)
        self.charts = {}
        strokes = _strokes()
        for key, title in (("fps", "FRAME RATE"), ("cpu", "CPU"), ("ram", "MEMORY"), ("gpu", "GPU"),
                           ("vram", "GPU MEMORY")):
            self.charts[key] = self._card(title, strokes[key], accent=key == "fps")
        graph_scroll = scrolled(self.graphs)
        graph_scroll.set_size_request(330, -1)
        graph_scroll.set_hexpand(False)
        self.graph_scroll = graph_scroll
        body.append(graph_scroll)
        root.append(body)

        # footer
        foot = box(False, 12, "footer")
        self.status = label("Starting…", "meta")
        self.status.set_hexpand(True)
        foot.append(self.status)
        foot.append(label("Closing this window stops the game.", "meta"))
        root.append(foot)

        self._metrics_id = GLib.timeout_add_seconds(1, self._tick)
        self._flush_id = GLib.timeout_add(120, self._flush)
        self.connect("close-request", self._on_close_request)
        self.connect("map", lambda *_: (self.status.set_text("Running."), self._update_elapsed()))
        theme.on_change(self._on_theme)
        self._monitor.sample()

    # ---------------------------------------------------------------------------------- graphs

    def _card(self, title: str, color: str, accent: bool = False):
        card = box(True, 0, "graphcard")
        header = box(False, 4)
        t = label(title, "field")
        t.set_hexpand(True)
        header.append(t)
        value = label("—", "mono12", xalign=1)
        if accent:
            # The frame rate is the reading people watch: it wears the accent, like a report's median.
            value.add_css_class("accent-text")
        header.append(value)
        chart = ChartSurface(stroke=color, grid=theme.palette()["line"])
        margins(chart, top=9)
        toggle = button("▾", "ghost")

        def flip():
            chart.set_visible(not chart.get_visible())
            toggle.set_label("▾" if chart.get_visible() else "▸")
        toggle.connect("clicked", lambda _b: flip())
        header.append(toggle)
        card.append(header)
        card.append(chart)
        self.graphs.append(card)
        return value, chart

    def _on_theme(self, _dark: bool) -> None:
        palette = theme.palette()
        strokes = _strokes()
        for key, (_v, chart) in self.charts.items():
            chart.set_grid(palette["line"])
            chart.stroke = strokes[key]
            chart.queue_draw()

    # ------------------------------------------------------------------------------ frame rate

    def attach_recorder(self, recorder) -> None:
        """The session recorder owns the frame-rate source; this window just shows it live."""
        if self._recorder is not None:
            self._recorder.on_fps = None
        self._recorder = recorder
        recorder.on_fps = self._on_fps

    def _on_fps(self, fps: float) -> None:
        GLib.idle_add(self._add_fps, fps)

    def _add_fps(self, fps: float):
        try:
            value = float(fps)
        except (TypeError, ValueError):
            return False
        if not math.isfinite(value) or value <= 0:
            return False
        v, chart = self.charts["fps"]
        # Let the scale grow with the build: 30, 60, 120 and above use their own ceiling. It never
        # shrinks, so a slow patch does not rescale the whole line.
        ceiling = max(60.0, math.ceil(value * 1.2 / 30) * 30)
        if ceiling > chart.maximum:
            chart.maximum = ceiling
        chart.add(value)
        v.set_text(f"{value:.0f} fps")
        return False

    def _tick(self):
        m = self._monitor.sample()
        ram_total = m.ram_total_gb if m.ram_total_gb > 0 else self._ram_total
        v, c = self.charts["cpu"]
        v.set_text(f"{m.cpu_percent:.0f}%")
        c.add(m.cpu_percent)
        v, c = self.charts["ram"]
        v.set_text(f"{m.ram_used_gb:.1f} / {ram_total:.1f} GB · {m.ram_used_gb * 100 / ram_total:.0f}%"
                   if ram_total > 0 else f"{m.ram_used_gb:.1f} GB")
        c.add(m.ram_used_gb * 100 / ram_total if ram_total > 0 else 0)
        v, c = self.charts["gpu"]
        v.set_text(f"{m.gpu_percent:.0f}%")
        c.add(m.gpu_percent)
        v, c = self.charts["vram"]
        vt = m.vram_total_gb if m.vram_total_gb > 0 else 0
        v.set_text(f"{m.vram_used_gb:.1f} / {vt:.0f} GB · {m.vram_used_gb * 100 / vt:.0f}%"
                   if vt > 0 else f"{m.vram_used_gb:.1f} GB")
        c.add(m.vram_used_gb * 100 / vt if vt > 0 else m.vram_used_gb)
        self._update_elapsed()
        return True

    def _toggle_graphs(self) -> None:
        self._graphs_visible = not self._graphs_visible
        self.graph_scroll.set_visible(self._graphs_visible)
        self.graphs_button.set_label("Hide graphs" if self._graphs_visible else "Show graphs")

    # ---------------------------------------------------------------------------------- output

    def append(self, line: str) -> None:
        clean = ANSI.sub("", line).rstrip()
        debug_log.write("console", clean)
        self._pending.append(clean)
        if len(self._pending) > 4000:
            self._flush()

    def _flush(self):
        if self._pending:
            text = "\n".join(self._pending) + "\n"
            self._pending.clear()
            buf = self.buffer
            # A long session produces megabytes of output; trim so every append stays cheap.
            if buf.get_char_count() > 60_000:
                start = buf.get_start_iter()
                cut = buf.get_iter_at_offset(buf.get_char_count() - 40_000)
                buf.delete(start, cut)
            buf.insert(buf.get_end_iter(), text)
            if not (hasattr(self, "is_suspended") and self.is_suspended()):
                adj = self.scroller.get_vadjustment()
                GLib.idle_add(lambda: (adj.set_value(adj.get_upper()), False)[1])
        return True

    def _update_elapsed(self) -> None:
        span = int((self._ended or time.monotonic()) - self._started)
        self.elapsed.set_text(f"console · {span // 60:02d}:{span % 60:02d} elapsed"
                              + (" · finished" if self._finished else " · live"))

    # ---------------------------------------------------------------------------------- state

    def mark_finished(self, exit_code: int) -> None:
        if self._finished and self._ended:
            return
        self._finished = True
        self.pad_close_guard = False
        self._ended = time.monotonic()
        self.stop_button.set_sensitive(False)
        self.status.set_text("Process exited." if exit_code == 0 else f"Process exited with code {exit_code}.")
        self._flush()
        self._update_elapsed()

    def mark_stopped(self) -> None:
        self._finished = True
        self.pad_close_guard = False
        self._ended = time.monotonic()
        self.stop_button.set_sensitive(False)
        self.status.set_text("Stopped.")
        self._flush()
        self._update_elapsed()

    def close_without_prompt(self) -> None:
        self._finished = True
        self.pad_close_guard = False
        self.close()

    def _stop_clicked(self) -> None:
        self.status.set_text("Stopping…")
        self.stop_button.set_sensitive(False)
        self._stop()

    def _on_close_request(self, *_):
        if self._finished:
            self._dispose()
            return False
        # A second close request while the confirm is open must not stack another prompt.
        if self._prompting:
            return True
        self._prompting = True

        def answer(ok: bool):
            self._prompting = False
            if ok:
                self._stop()
                self._finished = True
                self.pad_close_guard = False
                self.close()
        confirm(self, "Are you sure you want to exit?", "The game will be closed.", "Stop and close", answer)
        return True

    def _dispose(self) -> None:
        if self._recorder is not None:
            self._recorder.on_fps = None
            self._recorder = None
        for sid in (self._metrics_id, self._flush_id):
            if sid:
                GLib.source_remove(sid)
        self._metrics_id = self._flush_id = 0
        self._monitor.dispose()
        theme.off_change(self._on_theme)
