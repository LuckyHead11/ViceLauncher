"""ConsoleWindow: a live session console with output, frame-rate stats and system graphs."""

from __future__ import annotations

import math
import re
import time
from typing import Callable, List, Optional

from gi.repository import Gdk, GLib, Gtk

from ..services import debug_log, session_reports
from ..services.session_reports import Reading
from ..services.system_monitor import SystemMonitor
from . import theme
from .chart import ChartSurface, _rgb
from .widgets import (PrimaryButton, box, button, confirm, copy_text, fit_to_screen, label, margins, scrolled,
                      style_window, text_view)

ANSI = re.compile(r"\x1B\[[0-9;?]*[A-Za-z]")
ERROR_LINE = re.compile(r"\b(error|failed|fatal|exception|panic)\b", re.IGNORECASE)
WARN_LINE = re.compile(r"\bwarn(ing)?\b", re.IGNORECASE)

BAND_COLORS = ("danger", "danger", "warn", "warn", "chart2", "accent", "success")
BAND_CLASSES = ("danger-text", "danger-text", "warn-text", "warn-text", "muted", "accent-text", "success-text")


def _bytes(value: float) -> str:
    if value <= 0:
        return "—"
    if value >= 1024 ** 3:
        return f"{value / 1024 ** 3:.1f} GB"
    return f"{value / 1024 ** 2:.0f} MB"


def _duration(seconds: float) -> str:
    span = int(max(0.0, seconds))
    if span >= 3600:
        return f"{span // 3600} h {(span % 3600) // 60:02d} min"
    if span >= 60:
        return f"{span // 60} min {span % 60:02d} s"
    return f"{span} s"


class _BandBar(Gtk.DrawingArea):
    """A thin stacked bar: how much of the session sat in each frame-rate band."""

    def __init__(self) -> None:
        super().__init__()
        self.set_content_height(10)
        self.set_hexpand(True)
        self._bands: list = []
        self.set_draw_func(self._draw)

    def set_bands(self, bands) -> None:
        self._bands = list(bands)
        self.queue_draw()

    def _draw(self, _area, cr, width: int, height: int) -> None:
        if width <= 1 or height <= 1:
            return
        palette = theme.palette()
        r, g, b = _rgb(palette["panel2"])
        cr.set_source_rgb(r, g, b)
        cr.rectangle(0, 0, width, height)
        cr.fill()
        x = 0.0
        for i, band in enumerate(self._bands):
            pct = max(0.0, min(100.0, float(getattr(band, "percent", 0.0))))
            if pct <= 0:
                continue
            seg = width * pct / 100.0
            r, g, b = _rgb(palette[BAND_COLORS[min(i, len(BAND_COLORS) - 1)]])
            cr.set_source_rgb(r, g, b)
            cr.rectangle(x, 0, max(1.0, seg - 1.0 if x + seg < width else seg), height)
            cr.fill()
            x += seg


class ConsoleWindow(Gtk.Window):
    def __init__(self, app: Gtk.Application, port_name: str, vram_total_gb: float, ram_total_gb: float,
                 stop: Callable[[], None], gpu_name: str = "", cpu_name: str = "", build: str = "") -> None:
        super().__init__(application=app, title=f"{port_name} · console")
        style_window(self)
        fit_to_screen(self, 1300, 820)
        # A spectator window: it must not take the focus from the game when it appears.
        # GTK4 removed set_focus_on_map, so guard it instead of crashing the console.
        if hasattr(self, "set_focus_on_map"):
            self.set_focus_on_map(False)
        # B/Back must not open a close prompt the pad cannot answer; Stop is the pad's way out.
        self.pad_close_guard = True
        self._prompting = False
        self._stop = stop
        self._ram_total = float(ram_total_gb or 0)
        self._vram_total = float(vram_total_gb or 0)
        self._started = time.monotonic()
        self._started_wall = time.strftime("%H:%M:%S")
        self._ended: Optional[float] = None
        self._finished = False
        self._pending: list = []
        self._graphs_visible = True
        self._sidebar_width = 432
        self._sidebar_positioned = False
        self.set_resizable(True)
        self._recorder = None
        self._monitor = SystemMonitor(vram_total_gb)
        self._fallback: List[Reading] = []
        self._last_fps = 0.0
        self._line_count = 0
        self._warn_count = 0
        self._error_count = 0
        self._cpu_sum = self._cpu_peak = 0.0
        self._gpu_sum = self._gpu_peak = 0.0
        self._ram_pct_sum = self._ram_pct_peak = self._ram_used_peak = 0.0
        self._vram_pct_sum = self._vram_pct_peak = self._vram_used_peak = 0.0
        self._cpu_n = self._gpu_n = self._ram_n = self._vram_n = 0
        self._bands_sig = ""
        self._last_bands: list = []
        self._metrics_id = 0
        self._flush_id = 0
        self._build = (build or "").strip()
        self._rig_text = "  ·  ".join(p for p in ((gpu_name or "").strip(), (cpu_name or "").strip()) if p)

        root = box(True)
        self.set_child(root)

        # ------------------------------------------------------------------------------ header
        head = box(False, 12, "consolehead")
        titles = box(True, 2)
        titles.set_hexpand(True)
        topline = box(False, 8)
        self.status_dot = label("●", "console-dot", "success-text")
        self.status_badge = label("LIVE", "field")
        self.name_label = label(port_name, "h1")
        topline.append(self.status_dot)
        topline.append(self.status_badge)
        topline.append(self.name_label)
        titles.append(topline)
        subline = box(False, 12)
        self.elapsed = label("00:00 elapsed", "mono12")
        subline.append(self.elapsed)
        self.build_label = label("build " + self._build, "meta", "small") if self._build else None
        if self.build_label is not None:
            subline.append(self.build_label)
        self.rig_label = label(self._rig_text, "meta", "small") if self._rig_text else None
        if self.rig_label is not None:
            subline.append(self.rig_label)
        titles.append(subline)
        head.append(titles)
        self.graphs_button = button("Hide sidebar", "secondary", self._toggle_graphs,
                                    "Hide or show the statistics sidebar")
        head.append(self.graphs_button)
        self.stop_button = PrimaryButton("Stop", self._stop_clicked)
        head.append(self.stop_button.widget)
        root.append(head)

        # ------------------------------------------------------------------------------- body
        # A Paned keeps the output and the sidebar independent: drag the divider or hide the sidebar.
        body = Gtk.Paned.new(Gtk.Orientation.HORIZONTAL)
        body.set_vexpand(True)
        body.set_hexpand(True)
        body.set_wide_handle(False)
        body.set_resize_start_child(True)
        body.set_resize_end_child(True)
        body.set_shrink_start_child(True)
        body.set_shrink_end_child(True)
        self.paned = body

        left = box(True)
        left.set_hexpand(True)
        out_head = box(False, 10)
        out_head.set_margin_start(24)
        out_head.set_margin_end(18)
        out_head.set_margin_top(14)
        out_head.set_margin_bottom(9)
        out_title = label("OUTPUT", "field")
        out_title.set_valign(Gtk.Align.CENTER)
        out_head.append(out_title)
        self.output_stats = label("0 lines", "meta", "small")
        self.output_stats.set_hexpand(True)
        self.output_stats.set_valign(Gtk.Align.CENTER)
        self.output_stats.set_margin_start(8)
        out_head.append(self.output_stats)
        self.copy_button = button("Copy output", "ghost", self._copy_output)
        out_head.append(self.copy_button)
        left.append(out_head)

        out_frame = box(True, 0, "consoleoutput")
        out_frame.set_vexpand(True)
        self.text = text_view("console")
        self.buffer = self.text.get_buffer()
        self.scroller = scrolled(self.text, h=True)
        self.scroller.set_hexpand(True)
        self.scroller.set_vexpand(True)
        out_frame.append(self.scroller)
        margins(out_frame, left=22, right=18, bottom=18)
        left.append(out_frame)
        body.set_start_child(left)

        self.graphs = box(True, 0, "graphs")
        self._build_dashboard()
        self.graph_scroll = scrolled(self.graphs)
        self.graph_scroll.set_size_request(260, -1)
        self.graph_scroll.set_hexpand(False)
        body.set_end_child(self.graph_scroll)
        root.append(body)

        # ----------------------------------------------------------------------------- footer
        foot = box(False, 12, "footer")
        self.status = label("Starting…", "meta")
        self.status.set_hexpand(True)
        foot.append(self.status)
        foot.append(label("Closing this window stops the game. Live readings refresh every second.", "meta"))
        root.append(foot)

        self._update_elapsed()
        self._update_output_stats()
        self._monitor.sample()
        self._metrics_id = GLib.timeout_add_seconds(1, self._tick)
        self._flush_id = GLib.timeout_add(120, self._flush)
        self.connect("close-request", self._on_close_request)
        self.connect("map", self._on_map)
        theme.on_change(self._on_theme)

    def _on_map(self, *_args) -> None:
        if not self._sidebar_positioned:
            self._sidebar_positioned = True
            width = self.get_width()
            if width > 0:
                self.paned.set_position(max(240, width - self._sidebar_width))
        self._set_status("LIVE", "success-text", "Running.")
        self._update_elapsed()

    # ------------------------------------------------------------------------------ dashboard

    def _build_dashboard(self) -> None:
        host = box(True, 10)
        margins(host, top=16, right=18, bottom=20, left=18)

        # ---- frame-rate hero card ----
        card = box(True, 0, "consolecard")
        head = box(False, 8)
        title = label("FRAME RATE", "field")
        title.set_hexpand(True)
        head.append(title)
        head.append(label("LIVE", "field"))
        card.append(head)

        big = box(False, 0)
        big.set_margin_top(2)
        self.fps_value = label("—", "consolebig")
        big.append(self.fps_value)
        unit = label("fps", "consoleunit")
        unit.set_valign(Gtk.Align.END)
        unit.set_margin_start(6)
        unit.set_margin_bottom(8)
        big.append(unit)
        self.frame_ms = label("— ms / frame", "mono", "muted", xalign=1.0)
        self.frame_ms.set_hexpand(True)
        self.frame_ms.set_valign(Gtk.Align.END)
        self.frame_ms.set_margin_bottom(8)
        big.append(self.frame_ms)
        card.append(big)

        self.fps_chart = ChartSurface(stroke=theme.palette()["accent"], grid=theme.palette()["line"],
                                      capacity=120, maximum=60, height=108)
        self.fps_max = label("60", "tiny", "muted", xalign=1.0)
        self.fps_max.set_vexpand(True)
        self.fps_max.set_valign(Gtk.Align.START)
        card.append(margins(self._plot_row(self.fps_chart, self.fps_max, "0"), top=9))

        stats = Gtk.Grid()
        stats.set_column_homogeneous(True)
        stats.set_column_spacing(12)
        stats.set_margin_top(12)
        self.fps_avg = self._stat_cell(stats, 0, "AVG FPS")
        self.fps_median = self._stat_cell(stats, 1, "MEDIAN")
        self.fps_low1 = self._stat_cell(stats, 2, "1% LOW")
        self.fps_low5 = self._stat_cell(stats, 3, "5% LOW")
        card.append(stats)

        self.fps_meta = label("Waiting for the port's frame-rate line.", "meta", "small", wrap=True)
        card.append(margins(self.fps_meta, top=8))

        card.append(margins(label("TIME IN BANDS", "field"), top=14))
        self.band_empty = label("Frame-rate readings will fill this in.", "meta", "small", wrap=True)
        card.append(margins(self.band_empty, top=5))
        self.band_bar = _BandBar()
        self.band_bar.set_visible(False)
        card.append(margins(self.band_bar, top=6))
        self.band_legend = Gtk.FlowBox()
        self.band_legend.set_selection_mode(Gtk.SelectionMode.NONE)
        self.band_legend.set_column_spacing(10)
        self.band_legend.set_row_spacing(4)
        self.band_legend.set_max_children_per_line(4)
        self.band_legend.set_valign(Gtk.Align.START)
        self.band_legend.set_visible(False)
        card.append(margins(self.band_legend, top=7))
        host.append(card)

        # ---- live system cards, two by two ----
        sys_grid = Gtk.Grid()
        sys_grid.set_column_homogeneous(True)
        sys_grid.set_column_spacing(10)
        sys_grid.set_row_spacing(10)
        self.cards = {
            "cpu": self._system_card(sys_grid, 0, 0, "CPU", "chart1"),
            "gpu": self._system_card(sys_grid, 0, 1, "GPU", "chart3"),
            "ram": self._system_card(sys_grid, 1, 0, "MEMORY", "chart2"),
            "vram": self._system_card(sys_grid, 1, 1, "GPU MEMORY", "chart4"),
        }
        host.append(sys_grid)

        # ---- session facts ----
        session = box(True, 0, "consolecard")
        session.append(label("SESSION", "field"))
        self.session_started = self._info_row(session, "Started")
        self.session_build = self._info_row(session, "Build")
        self.session_rig = self._info_row(session, "Hardware")
        self.memory_value = self._info_row(session, "Game memory")
        self.session_started.set_text(self._started_wall)
        self.session_build.set_text(self._build or "—")
        self.session_rig.set_text(self._rig_text or "—")
        host.append(session)

        self.graphs.append(host)

    @staticmethod
    def _plot_row(chart: ChartSurface, max_label: Gtk.Label, bottom_text: str) -> Gtk.Box:
        row = box(False, 4)
        scale = box(True, 0)
        scale.set_size_request(34, -1)
        bottom = label(bottom_text, "tiny", "muted", xalign=1.0)
        bottom.set_valign(Gtk.Align.END)
        max_label.set_valign(Gtk.Align.START)
        scale.append(max_label)
        scale.append(bottom)
        row.append(scale)
        chart.set_hexpand(True)
        row.append(chart)
        return row

    @staticmethod
    def _stat_cell(grid: Gtk.Grid, column: int, caption: str) -> Gtk.Label:
        cell = box(True, 2)
        cell.append(label(caption, "field"))
        value = label("—", "consolevalue")
        cell.append(value)
        grid.attach(cell, column, 0, 1, 1)
        return value

    def _system_card(self, host: Gtk.Grid, row: int, column: int, title: str, color_key: str) -> dict:
        card = box(True, 0, "consolecard")
        card.set_hexpand(True)
        card.append(label(title, "field"))
        value = label("—", "mono12")
        value.set_margin_top(2)
        card.append(value)
        chart = ChartSurface(stroke=theme.palette()[color_key], grid=theme.palette()["line"],
                             capacity=120, maximum=100, height=48)
        max_label = label("100%", "tiny", "muted", xalign=1.0)
        max_label.set_vexpand(True)
        card.append(margins(self._plot_row(chart, max_label, "0"), top=6))
        detail = label("avg —  ·  peak —", "meta", "small", wrap=True)
        card.append(margins(detail, top=6))
        host.attach(card, column, row, 1, 1)
        return {"value": value, "chart": chart, "detail": detail, "color": color_key}

    @staticmethod
    def _info_row(host: Gtk.Box, caption: str) -> Gtk.Label:
        row = box(False, 10)
        row.set_margin_top(6)
        key = label(caption, "meta", "small")
        key.set_size_request(88, -1)
        key.set_valign(Gtk.Align.START)
        row.append(key)
        value = label("—", "mono", "small", wrap=True)
        value.set_hexpand(True)
        row.append(value)
        host.append(row)
        return value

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
        if not math.isfinite(value) or value <= 0 or value > session_reports.MAX_TRACKED_FPS:
            return False
        self._last_fps = value
        self._fallback.append(Reading(max(0.0, time.monotonic() - self._started), value))
        # Let the scale grow with the build: 30, 60, 120 and above use their own ceiling. It never
        # shrinks, so a slow patch does not rescale the whole line.
        ceiling = max(60.0, math.ceil(value * 1.2 / 30) * 30)
        if ceiling > self.fps_chart.maximum:
            self.fps_chart.maximum = ceiling
            self.fps_max.set_text(f"{ceiling:.0f}")
        self.fps_chart.add(value)
        self.fps_value.set_text(f"{value:.0f}")
        self.frame_ms.set_text(f"{1000.0 / value:.1f} ms / frame")
        return False

    def _refresh_fps_stats(self) -> None:
        readings = self._fallback
        seconds = (self._ended or time.monotonic()) - self._started
        if self._recorder is not None:
            rec_seconds, rec_readings = self._recorder.live_frame_data()
            if rec_readings:
                readings, seconds = rec_readings, rec_seconds
        stats = session_reports.compute(readings, seconds, 0.0) if readings else None
        if stats is None or stats.avg <= 0:
            for value in (self.fps_avg, self.fps_median, self.fps_low1, self.fps_low5):
                value.set_text("—")
            self.fps_meta.set_text("Waiting for the port's frame-rate line.")
            self._update_bands(None)
            return
        self.fps_avg.set_text(f"{stats.avg:.1f}")
        self.fps_median.set_text(f"{stats.median:.1f}")
        self.fps_low1.set_text(f"{stats.low1:.1f}")
        self.fps_low5.set_text(f"{stats.low5:.1f}")
        self.fps_meta.set_text(f"{stats.frames:,} frames  ·  {_duration(stats.measured)} measured")
        self._update_bands(stats.bands)

    def _update_bands(self, bands) -> None:
        self._last_bands = list(bands) if bands else []
        if not bands or sum(getattr(b, "percent", 0.0) for b in bands) <= 0:
            self.band_empty.set_visible(True)
            self.band_bar.set_visible(False)
            self.band_legend.set_visible(False)
            self._bands_sig = ""
            return
        signature = "|".join(f"{getattr(b, 'percent', 0.0):.1f}" for b in bands)
        if signature == self._bands_sig:
            return
        self._bands_sig = signature
        self.band_empty.set_visible(False)
        self.band_bar.set_visible(True)
        self.band_legend.set_visible(True)
        self.band_bar.set_bands(bands)
        child = self.band_legend.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.band_legend.remove(child)
            child = nxt
        for i, band in enumerate(bands):
            pct = float(getattr(band, "percent", 0.0))
            if pct <= 0:
                continue
            legend = box(False, 4)
            cls = BAND_CLASSES[min(i, len(BAND_CLASSES) - 1)]
            legend.append(label("●", cls, "tiny"))
            legend.append(label(band.label, "meta", "small"))
            legend.append(label(f"{pct:0.0f}%", "mono", "tiny", "muted"))
            self.band_legend.append(legend)

    # ------------------------------------------------------------------------------- system

    def _tick(self):
        m = self._monitor.sample()
        ram_total = m.ram_total_gb if m.ram_total_gb > 0 else self._ram_total
        if m.ram_total_gb > 0:
            self._ram_total = m.ram_total_gb
        vram_total = m.vram_total_gb if m.vram_total_gb > 0 else self._vram_total

        self._cpu_sum += m.cpu_percent
        self._cpu_n += 1
        self._cpu_peak = max(self._cpu_peak, m.cpu_percent)
        cpu = self.cards["cpu"]
        cpu["value"].set_text(f"{m.cpu_percent:.0f}%")
        cpu["detail"].set_text(f"avg {self._cpu_sum / self._cpu_n:.0f}%  ·  peak {self._cpu_peak:.0f}%")
        cpu["chart"].add(m.cpu_percent)

        self._gpu_sum += m.gpu_percent
        self._gpu_n += 1
        self._gpu_peak = max(self._gpu_peak, m.gpu_percent)
        gpu = self.cards["gpu"]
        gpu["value"].set_text(f"{m.gpu_percent:.0f}%")
        gpu["detail"].set_text(f"avg {self._gpu_sum / self._gpu_n:.0f}%  ·  peak {self._gpu_peak:.0f}%")
        gpu["chart"].add(m.gpu_percent)

        ram_pct = m.ram_used_gb * 100 / ram_total if ram_total > 0 else 0.0
        self._ram_pct_sum += ram_pct
        self._ram_n += 1
        self._ram_pct_peak = max(self._ram_pct_peak, ram_pct)
        self._ram_used_peak = max(self._ram_used_peak, m.ram_used_gb)
        ram = self.cards["ram"]
        ram["value"].set_text(f"{m.ram_used_gb:.1f}/{ram_total:.1f} GB · {ram_pct:.0f}%"
                              if ram_total > 0 else f"{m.ram_used_gb:.1f} GB")
        ram["detail"].set_text(f"avg {self._ram_pct_sum / self._ram_n:.0f}%  ·  "
                               f"peak {self._ram_pct_peak:.0f}% ({self._ram_used_peak:.1f} GB)")
        ram["chart"].add(ram_pct)

        vram_pct = m.vram_used_gb * 100 / vram_total if vram_total > 0 else 0.0
        self._vram_pct_sum += vram_pct
        self._vram_n += 1
        self._vram_pct_peak = max(self._vram_pct_peak, vram_pct)
        self._vram_used_peak = max(self._vram_used_peak, m.vram_used_gb)
        vram = self.cards["vram"]
        vram["value"].set_text(f"{m.vram_used_gb:.1f}/{vram_total:.1f} GB · {vram_pct:.0f}%"
                               if vram_total > 0 else f"{m.vram_used_gb:.1f} GB")
        vram["detail"].set_text(f"avg {self._vram_pct_sum / self._vram_n:.0f}%  ·  "
                                f"peak {self._vram_pct_peak:.0f}% ({self._vram_used_peak:.1f} GB)")
        vram["chart"].add(vram_pct)

        self._refresh_fps_stats()
        self._update_memory()
        self._update_elapsed()
        self._update_output_stats()
        return True

    def _update_memory(self) -> None:
        if self._recorder is None:
            self.memory_value.set_text("—")
            return
        current, peak = self._recorder.live_memory()
        self.memory_value.set_text(f"{_bytes(current)} current  ·  {_bytes(peak)} peak" if peak > 0 else "—")

    def _on_theme(self, _dark: bool) -> None:
        palette = theme.palette()
        strokes = {"fps": palette["accent"], "cpu": palette["chart1"], "gpu": palette["chart3"],
                   "ram": palette["chart2"], "vram": palette["chart4"]}
        for key, chart in (("fps", self.fps_chart), *((k, v["chart"]) for k, v in self.cards.items())):
            chart.set_grid(palette["line"])
            chart.stroke = strokes[key]
            chart.queue_draw()
        self.band_bar.queue_draw()

    # ------------------------------------------------------------------------------ controls

    def _copy_output(self) -> None:
        text = self.buffer.get_text(self.buffer.get_start_iter(), self.buffer.get_end_iter(), True)
        if copy_text(self, text):
            self.copy_button.set_label("Copied")
            GLib.timeout_add(1200, lambda: (self.copy_button.set_label("Copy output"), False)[1])

    def _toggle_graphs(self) -> None:
        if self._graphs_visible:
            width = self.paned.get_width()
            shown = width - self.paned.get_position()
            if shown > 120:
                self._sidebar_width = shown
            self.graph_scroll.set_visible(False)
            self._graphs_visible = False
            self.graphs_button.set_label("Show sidebar")
            return
        self.graph_scroll.set_visible(True)
        self._graphs_visible = True
        self.graphs_button.set_label("Hide sidebar")

        def restore():
            width = self.paned.get_width()
            if width > 0:
                self.paned.set_position(max(240, width - max(260, self._sidebar_width)))
            return False

        GLib.idle_add(restore)

    # ---------------------------------------------------------------------------------- output

    def append(self, line: str) -> None:
        clean = ANSI.sub("", line).rstrip()
        debug_log.write("console", clean)
        self._line_count += 1
        if ERROR_LINE.search(clean):
            self._error_count += 1
        elif WARN_LINE.search(clean):
            self._warn_count += 1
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
            self._update_output_stats()
        return True

    def _update_output_stats(self) -> None:
        parts = ["1 line" if self._line_count == 1 else f"{self._line_count:,} lines"]
        if self._warn_count:
            parts.append("1 warning" if self._warn_count == 1 else f"{self._warn_count:,} warnings")
        if self._error_count:
            parts.append("1 error" if self._error_count == 1 else f"{self._error_count:,} errors")
        self.output_stats.set_text("  ·  ".join(parts))

    def tail_text(self, lines: int = 120, contains: str = "") -> str:
        """Last lines of console output, optionally filtered, for MCP tools."""
        text = self.buffer.get_text(self.buffer.get_start_iter(), self.buffer.get_end_iter(), True)
        rows = text.splitlines()
        needle = (contains or "").strip().lower()
        if needle:
            rows = [line for line in rows if needle in line.lower()]
        return "\n".join(rows[-max(1, int(lines)):])

    def snapshot(self) -> dict:
        """Structured live stats for the get_console_stats MCP tool."""
        self._refresh_fps_stats()
        return {
            "port": self.name_label.get_text(),
            "status": self.status_badge.get_text(),
            "elapsed": self.elapsed.get_text(),
            "finished": self._finished,
            "fps": self.fps_value.get_text(),
            "frame_ms": self.frame_ms.get_text(),
            "avg_fps": self.fps_avg.get_text(),
            "median_fps": self.fps_median.get_text(),
            "low_1pct_fps": self.fps_low1.get_text(),
            "low_5pct_fps": self.fps_low5.get_text(),
            "fps_meta": self.fps_meta.get_text(),
            "bands": [{"label": getattr(b, "label", ""), "percent": getattr(b, "percent", 0.0)}
                      for b in self._last_bands],
            "cpu": self.cards["cpu"]["value"].get_text(),
            "cpu_detail": self.cards["cpu"]["detail"].get_text(),
            "gpu": self.cards["gpu"]["value"].get_text(),
            "gpu_detail": self.cards["gpu"]["detail"].get_text(),
            "memory": self.cards["ram"]["value"].get_text(),
            "memory_detail": self.cards["ram"]["detail"].get_text(),
            "vram": self.cards["vram"]["value"].get_text(),
            "vram_detail": self.cards["vram"]["detail"].get_text(),
            "game_memory": self.memory_value.get_text(),
            "output_lines": self._line_count,
            "output_warnings": self._warn_count,
            "output_errors": self._error_count,
        }

    def _update_elapsed(self) -> None:
        span = int((self._ended or time.monotonic()) - self._started)
        self.elapsed.set_text(f"{span // 3600:02d}:{span % 3600 // 60:02d}:{span % 60:02d} elapsed")

    # ---------------------------------------------------------------------------------- state

    def _set_status(self, badge: str, tone: str, footer: str) -> None:
        self.status_badge.set_text(badge)
        for cls in ("success-text", "warn-text", "danger-text", "muted"):
            self.status_dot.remove_css_class(cls)
        self.status_dot.add_css_class(tone)
        self.status.set_text(footer)

    def _stop_metrics(self) -> None:
        if self._metrics_id:
            GLib.source_remove(self._metrics_id)
            self._metrics_id = 0

    def mark_finished(self, exit_code: int) -> None:
        if self._finished and self._ended:
            return
        self._finished = True
        self.pad_close_guard = False
        self._ended = time.monotonic()
        self._stop_metrics()
        self.stop_button.set_sensitive(False)
        if exit_code == 0:
            self._set_status("FINISHED", "muted", "Process exited.")
        else:
            self._set_status("EXITED", "danger-text", f"Process exited with code {exit_code}.")
        self._flush()
        self._refresh_fps_stats()
        self._update_memory()
        self._update_elapsed()

    def mark_stopped(self) -> None:
        self._finished = True
        self.pad_close_guard = False
        self._ended = time.monotonic()
        self._stop_metrics()
        self.stop_button.set_sensitive(False)
        self._set_status("STOPPED", "warn-text", "Stopped.")
        self._flush()
        self._refresh_fps_stats()
        self._update_memory()
        self._update_elapsed()

    def close_without_prompt(self) -> None:
        self._finished = True
        self.pad_close_guard = False
        self.close()

    def _stop_clicked(self) -> None:
        self._set_status("STOPPING", "warn-text", "Stopping…")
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
            # Cancel closes the prompt, not the console: allow the next close request to ask again.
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
        for attr in ("_metrics_id", "_flush_id"):
            sid = getattr(self, attr, 0)
            if sid:
                GLib.source_remove(sid)
                setattr(self, attr, 0)
        self._monitor.dispose()
        theme.off_change(self._on_theme)
