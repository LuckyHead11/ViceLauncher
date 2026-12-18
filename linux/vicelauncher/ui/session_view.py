"""A session report as a page in the Sessions tab: the figures, a graph per series, the bands.

The same order, labels and empty-state wording as the Windows report, drawn with the launcher's
own theme classes. It is built into the tab, not a window of its own, so Back returns to the list
and the pad keeps its place.
"""

from __future__ import annotations

import datetime as _dt
import os
from typing import Callable, List, Optional, Sequence, Tuple

from gi.repository import Gdk, GdkPixbuf, Gtk

from .. import VERSION
from ..services import activity, board, port_store, session_reports
from . import theme
from .chart import ChartSurface
from .widgets import (background, box, button, confirm, divider, fit_to_screen, label, margins, open_uri,
                      scrolled, style_window)


def duration_text(seconds: float) -> str:
    span = max(0, int(seconds or 0))
    if span >= 3600:
        return f"{span // 3600} h {span % 3600 // 60:02d} min"
    if span >= 60:
        return f"{span // 60} min {span % 60:02d} s"
    return f"{span} s"


def session_when(epoch: float) -> str:
    try:
        return _dt.datetime.fromtimestamp(epoch).strftime("%d %b %Y, %H:%M")
    except (OSError, ValueError, OverflowError):
        return "—"


def clock_text(seconds: float) -> str:
    span = max(0, int(seconds or 0))
    if span >= 3600:
        return f"{span // 3600}:{span % 3600 // 60:02d}:{span % 60:02d}"
    return f"{span // 60}:{span % 60:02d}"


def bytes_text(value: int) -> str:
    if value >= 1 << 30:
        return f"{value / (1 << 30):.1f} GB"
    if value >= 1 << 20:
        return f"{value / (1 << 20):.1f} MB"
    if value >= 1 << 10:
        return f"{value / 1024:.0f} KB"
    return f"{value} B"


def band_color(label: str) -> str:
    if label == "<15":
        return "danger"
    if label == "15-20":
        return "warn"
    if label in ("20-25", "25-30"):
        return "accent"
    return "success"


def _rgb(hex_color: str):
    rgba = Gdk.RGBA()
    rgba.parse(hex_color)
    return rgba.red, rgba.green, rgba.blue


def _clear(host: Gtk.Widget) -> None:
    child = host.get_first_child()
    while child is not None:
        nxt = child.get_next_sibling()
        host.remove(child)
        child = nxt


def _samples(report: session_reports.SessionReport) -> List[Tuple[float, float]]:
    return sorted((float(s.get("t") or 0), float(s.get("fps") or 0))
                  for s in (report.samples or []) if float(s.get("fps") or 0) >= 0)


def fps_block(report: session_reports.SessionReport, compact: bool) -> Gtk.Widget:
    """The frame-rate graph and its median: the same block on a card and in a report, only taller."""
    samples = _samples(report)
    if len(samples) < 2:
        frame = box(True, 0, "emptychart")
        frame.set_size_request(-1, 86 if compact else 128)
        frame.append(label("No frame data in this session", "meta", xalign=0.5))
        return margins(frame, top=10)

    palette = theme.palette()
    peak = max(value for _at, value in samples)
    block = box(True, 0)
    block.set_margin_top(10 if compact else 0)

    head = box(False, 0)
    peak_label = label(f"peak {peak:.1f} fps", "chartlabel")
    peak_label.set_hexpand(True)
    head.append(peak_label)
    head.append(label(f"median {report.median_fps:.1f} fps", "chartlabel", "accent", xalign=1))
    block.append(margins(head, bottom=5))

    chart = ChartSurface(stroke=palette["accent"], grid=palette["line"],
                         capacity=max(2, len(samples)), maximum=max(10.0, peak * 1.08),
                         height=64 if compact else 190)
    chart.reference = palette["accent"]
    chart.average = palette["text"]
    chart.low = palette["danger"]
    # Inside a card the whole tile is the button: the graph must not swallow the click.
    chart.set_can_target(False)
    shots = getattr(report, "shot_seconds", None) or []
    chart.plot(samples, max(report.seconds, samples[-1][0]), median=report.median_fps,
               average=report.avg_fps, low=report.low1_fps, marks=shots)
    block.append(chart)

    if compact:
        return block

    axis = box(False, 0)
    start = label("0:00", "chartlabel")
    start.set_hexpand(True)
    axis.append(start)
    axis.append(label(clock_text(report.seconds), "chartlabel", xalign=1))
    block.append(margins(axis, top=6))
    if shots:
        block.append(label(f"{len(shots)} screenshot{'s' if len(shots) != 1 else ''}, marked on the timeline",
                           "chartlabel"))
    return block


def _compare_band(report: session_reports.SessionReport) -> Optional[Gtk.Widget]:
    """This run against the port's own runs, so a figure has context."""
    if not report.has_frames:
        return None
    runs = [r for r in session_reports.list_reports()
            if r.port_id == report.port_id and r.has_frames]
    if len(runs) < 2:
        return None

    def weighted(pick: Callable[[session_reports.SessionReport], float]) -> float:
        total = weight = 0.0
        for row in runs:
            value = pick(row)
            if not value or value <= 0:
                continue
            w = row.measured_seconds if row.measured_seconds > 0 else row.seconds
            if w <= 0:
                continue
            total += value * w
            weight += w
        return total / weight if weight else 0.0

    avg = weighted(lambda r: r.avg_fps)
    low = weighted(lambda r: r.low1_fps)
    median = weighted(lambda r: r.median_fps)

    card = box(True, 0, "card")
    card.append(label(f"THIS RUN VS {report.port_name.upper()} \u00b7 {len(runs)} RUNS", "colhead"))
    card.append(margins(label("The port's own runs, weighted by how long each lasted.", "meta"), top=2))

    grid = Gtk.Grid(column_homogeneous=True, column_spacing=12)
    for index, (title, value, base) in enumerate(
            (("AVERAGE", report.avg_fps, avg), ("1% LOW", report.low1_fps, low),
             ("MEDIAN", report.median_fps, median))):
        cell = box(True, 1)
        delta = value - base
        text = label(f"{delta:+.1f} fps", "sessionv", ellipsize=True)
        text.add_css_class("success-text" if delta >= 0 else "danger-text")
        cell.append(text)
        cell.append(label(title, "colhead"))
        cell.append(label(f"run {value:.1f} \u00b7 port {base:.1f}", "meta"))
        grid.attach(cell, index, 0, 1, 1)
    card.append(margins(grid, top=10))
    return card


def _section(host: Gtk.Box, title: str, sub: str, content: Gtk.Widget) -> None:
    outer = box(True, 0)
    outer.set_margin_top(20)
    outer.append(margins(label(title, "colhead"), bottom=2))
    if sub:
        outer.append(margins(label(sub, "meta", wrap=True), bottom=6))
    frame = box(True, 0, "sectioncard")
    frame.append(content)
    outer.append(margins(frame, top=8))
    host.append(outer)


def _stat_cell(value: str, key: str, style: str = "sessionv", accent: bool = False) -> Gtk.Widget:
    cell = box(True, 1)
    text = label(value, style, ellipsize=True)
    if accent:
        text.add_css_class("accent")
    cell.append(text)
    cell.append(label(key, "colhead"))
    return cell


def _stat_band(report: session_reports.SessionReport) -> Gtk.Widget:
    has = report.has_frames
    big = Gtk.Grid(column_homogeneous=True, column_spacing=12)
    cells = [
        (f"{report.avg_fps:.1f} fps" if has else "—", "AVERAGE", False),
        (f"{report.median_fps:.1f} fps" if has else "—", "MEDIAN", True),
        (f"{report.low5_fps:.1f} fps" if has else "—", "5% LOW", False),
        (f"{report.low1_fps:.1f} fps" if has else "—", "1% LOW", False),
        (f"{report.frames:,}" if report.frames else "—", "FRAMES", False),
    ]
    for index, (value, key, accent) in enumerate(cells):
        big.attach(_stat_cell(value, key, accent=accent), index, 0, 1, 1)

    small = Gtk.Grid(column_homogeneous=True, column_spacing=12)
    facts = [
        (duration_text(report.seconds), "TIME PLAYED"),
        (bytes_text(report.peak_working_set) if report.peak_working_set else "—", "PEAK MEMORY"),
        (f"{report.peak_ram_percent:.1f}%" if report.peak_ram_percent else "—", "PEAK RAM"),
        (f"{report.peak_vram_gb:.1f} GB" if report.peak_vram_gb else "—", "PEAK VRAM"),
        (f"{report.avg_cpu_percent:.1f}%" if report.avg_cpu_percent else "—", "AVERAGE CPU"),
    ]
    for index, (value, key) in enumerate(facts):
        small.attach(_stat_cell(value, key, "sessionfact"), index, 0, 1, 1)

    band = box(True, 0, "sessionband")
    band.append(big)
    band.append(margins(divider(), top=12, bottom=10))
    band.append(small)
    return band


def _metric_card(title: str, color: str, points: Sequence[Tuple[float, float]], at_max: float,
                 peak: float, average: float, fmt: Callable[[float], str]) -> Gtk.Widget:
    card = box(True, 0, "metriccard")
    head = box(False, 0)
    name = label(title, "colhead")
    name.set_hexpand(True)
    head.append(name)
    head.append(label(f"peak {fmt(peak)} · avg {fmt(average)}", "chartlabel", xalign=1))
    card.append(head)

    palette = theme.palette()
    chart = ChartSurface(stroke=palette[color], grid=palette["line"], capacity=max(2, len(points)),
                         maximum=max(1.0, peak * 1.12), height=92)
    chart.reference = palette["text"]
    chart.plot(points, at_max, median=average)
    card.append(margins(chart, top=7))
    return card


class _BandBar(Gtk.DrawingArea):
    """The measured time as one bar, so the shares visibly add up to the whole session."""

    def __init__(self, bands: Sequence[dict]) -> None:
        super().__init__()
        palette = theme.palette()
        self._segments = [(float(band.get("percent") or 0), palette[band_color(str(band.get("label") or ""))])
                          for band in bands if float(band.get("percent") or 0) > 0.05]
        self.set_content_height(12)
        self.set_hexpand(True)
        self.set_draw_func(self._draw)

    def _draw(self, _area, cr, width: int, height: int) -> None:
        if width <= 1 or not self._segments:
            return
        total = sum(pct for pct, _color in self._segments) or 1.0
        x = 0.0
        for index, (pct, color) in enumerate(self._segments):
            span = width * pct / total
            gap = 2 if index < len(self._segments) - 1 else 0
            cr.set_source_rgb(*_rgb(color))
            cr.rectangle(x, 0, max(0.0, span - gap), height)
            cr.fill()
            x += span


def _legend_band(band: dict) -> Gtk.Widget:
    row = box(False, 4)
    row.append(label("●", "banddot", band_color(str(band.get("label") or ""))))
    row.append(label(f"{band.get('label') or '—'} fps", "chartvalue"))
    row.append(label(f"{float(band.get('seconds') or 0):.1f} s · {float(band.get('percent') or 0):.1f}%",
                     "chartlabel"))
    return row


def build_session_view(host: Gtk.Box, parent: Gtk.Window, settings, report: session_reports.SessionReport,
                       on_back: Callable[[], None]) -> Optional[Gtk.Widget]:
    """Fills host with one report, and returns the Back button so the focus can land on it."""
    _clear(host)
    has = report.has_frames

    back = button("←  All sessions", "secondary", on_back, tooltip="Back to the session list")
    back.set_halign(Gtk.Align.START)
    host.append(margins(back, bottom=10))

    head = box(False, 10)
    title = label(report.port_name, "sessiontitle", ellipsize=True)
    title.set_hexpand(True)
    head.append(title)
    share = button("Share to the Vice Board", "secondary")
    head.append(share)
    host.append(head)

    host.append(margins(label(f"{session_when(report.started)} · played {duration_text(report.seconds)}"
                              f" · build {report.build or 'unknown'}", "meta"), top=6))
    host.append(margins(label(report.machine, "meta", wrap=True), top=2))
    status = label("", "meta", wrap=True)
    host.append(margins(status, top=6))

    host.append(margins(_stat_band(report), top=16))
    compare = _compare_band(report)
    if compare is not None:
        host.append(margins(compare, top=10))

    if report.whole_session:
        host.append(margins(label("This session was shorter than the two-minute warm-up, "
                                  "so every reading counts.", "meta", wrap=True), top=8))
    elif report.skip_seconds:
        host.append(margins(label(f"The first {int(report.skip_seconds) // 60} minutes are left out of "
                                  f"every figure above: {report.measured_seconds / 60:.1f} minutes were measured.",
                                  "meta", wrap=True), top=8))
    if not has:
        host.append(margins(label("The launcher could not read the frames and this build did not print "
                                  "frame times, so only the time, memory and notes are here.",
                                  "meta", wrap=True), top=8))

    if len(_samples(report)) > 1:
        _section(host, "FRAME RATE OVER THE SESSION",
                 f"average {report.avg_fps:.1f} fps · the slowest 1% ran at {report.low1_fps:.1f} fps",
                 fps_block(report, compact=False))

    systems = [s for s in (report.system_samples or [])]
    if len(systems) > 1:
        span = max(report.seconds, float(systems[-1].get("t") or 0))
        grid = Gtk.FlowBox()
        grid.set_selection_mode(Gtk.SelectionMode.NONE)
        grid.set_min_children_per_line(1)
        grid.set_max_children_per_line(3)
        grid.set_homogeneous(True)
        grid.set_column_spacing(10)
        grid.set_row_spacing(10)
        grid.set_valign(Gtk.Align.START)

        def add(title: str, color: str, key: str, fmt: Callable[[float], str]) -> None:
            points = [(float(sample.get("t") or 0), float(sample.get(key) or 0)) for sample in systems]
            peak = max(value for _at, value in points)
            if peak <= 0:
                return
            average = sum(value for _at, value in points) / len(points)
            grid.append(_metric_card(title, color, points, span, peak, average, fmt))

        add("CPU", "chart1", "cpu", lambda v: f"{v:.0f}%")
        add("MEMORY", "chart2", "ram", lambda v: f"{v:.0f}%")
        add("GPU MEMORY", "chart4", "vram", lambda v: f"{v:.1f} GB")
        if grid.get_first_child() is not None:
            _section(host, "MACHINE OVER THE SESSION",
                     "Every five seconds while the port ran, each with its peak and average.", grid)
    else:
        _section(host, "MACHINE OVER THE SESSION", "",
                 margins(label("This session kept no machine readings; reports from older versions have none.",
                               "meta", wrap=True), top=2, bottom=2))

    bands = [band for band in (report.bands or []) if float(band.get("seconds") or 0) > 0]
    if bands:
        card = box(True, 0)
        card.append(_BandBar(bands))
        legend = Gtk.FlowBox()
        legend.set_selection_mode(Gtk.SelectionMode.NONE)
        legend.set_min_children_per_line(1)
        legend.set_max_children_per_line(7)
        legend.set_column_spacing(20)
        legend.set_row_spacing(2)
        legend.set_valign(Gtk.Align.START)
        for band in bands:
            legend.append(_legend_band(band))
        card.append(margins(legend, top=9))
        measured = sum(float(band.get("seconds") or 0) for band in bands)
        _section(host, "TIME IN EACH FRAME-RATE BAND",
                 f"{duration_text(measured)} measured · a reading stands for the time until the next one.", card)

    if report.build_notes:
        notes = box(True, 0)
        for note in report.build_notes:
            notes.append(margins(label("·  " + note, "meta", wrap=True), top=2, bottom=2))
        _section(host, "WHAT THE RUN REPORTED", "", notes)

    shot_entries: List[Tuple[str, float]] = []
    for index, name in enumerate(getattr(report, "shots", None) or []):
        path = session_reports.shot_path(report, name)
        if os.path.isfile(path):
            at = report.shot_seconds[index] if index < len(report.shot_seconds or []) else -1.0
            shot_entries.append((path, at))
    if shot_entries:
        shots_flow = Gtk.FlowBox()
        shots_flow.set_selection_mode(Gtk.SelectionMode.NONE)
        shots_flow.set_min_children_per_line(1)
        shots_flow.set_max_children_per_line(3)
        shots_flow.set_column_spacing(10)
        shots_flow.set_row_spacing(10)
        for index, (path, at) in enumerate(shot_entries):
            shot_btn = Gtk.Button()
            shot_btn.add_css_class("sessioncard")
            shot_body = box(True, 4)
            try:
                picture = Gtk.Picture.new_for_filename(path)
                picture.set_content_fit(Gtk.ContentFit.COVER)
                picture.set_size_request(220, 126)
                shot_body.append(picture)
            except Exception:  # noqa: BLE001 - a broken image still opens the file
                shot_body.append(label(os.path.basename(path), "meta"))
            caption = (f"{clock_text(at)} into the session" if at >= 0
                       else f"Screenshot {index + 1}")
            shot_body.append(label(caption, "meta", "small"))
            shot_btn.set_child(shot_body)
            shot_btn.set_tooltip_text("Open " + os.path.basename(path))
            shot_btn.connect("clicked", lambda _b, p=path: open_uri(parent, p))
            shots_flow.append(shot_btn)
        _section(host, "SCREENSHOTS",
                 f"{len(shot_entries)} kept on this PC. Click one to open it; when sharing, pick up to five.",
                 shots_flow)

    def share_clicked() -> None:
        # A port report is anonymous only. With sharing off there is no install for the board to
        # count, and nothing leaves the PC under a setting the player turned away from.
        if getattr(settings, "share_data", None) is not True:
            confirm(parent, "Port reports are anonymous only",
                    "Turn on anonymous sharing and send this one? It sends a random install id, this "
                    "machine's hardware, the launcher version and the session's numbers. No account, "
                    "name, file path or save.",
                    "Turn on and share", lambda ok: turn_on_and_share(ok))
            return
        open_share_dialog()

    def turn_on_and_share(ok: bool) -> None:
        if not ok:
            return
        settings.share_data = True
        board.install_id(settings)
        port_store.save_settings(settings)
        board.start(settings)
        open_share_dialog()

    def open_share_dialog() -> None:
        win = Gtk.Window(title="Share " + report.port_name, transient_for=parent, modal=True)
        style_window(win)
        fit_to_screen(win, 620, 660)
        root = margins(box(True, 10), 20, 22, 16, 22)
        root.append(label("Share " + report.port_name, "h-big", wrap=True))
        root.append(label(f"{session_when(report.started)} · {duration_text(report.seconds)} · "
                          f"build {report.build or 'unknown'}", "meta", wrap=True))
        facts = box(True, 3, "card")
        parts = [p.strip() for p in (report.machine or "").split("·")]
        for key, value in (("LAUNCHER", VERSION), ("PLAYTIME", duration_text(report.seconds)),
                           ("SYSTEM", "Linux"), ("GPU", parts[0] if parts else report.gpu),
                           ("CPU", parts[1] if len(parts) > 1 else "-"),
                           ("RAM", parts[2] if len(parts) > 2 else "-")):
            row = box(False, 10)
            k = label(key, "colhead")
            k.set_size_request(96, -1)
            row.append(k)
            row.append(label(value or "-", "meta", wrap=True))
            facts.append(row)
        root.append(facts)

        chosen: dict = {}
        count_label = label("", "colhead")
        msg = label("", "warn", wrap=True)
        update_count: Callable[[], None] = lambda: None
        if shot_entries:
            head = box(False, 8)
            t = label("SCREENSHOTS", "colhead")
            t.set_hexpand(True)
            head.append(t)
            head.append(count_label)
            root.append(margins(head, top=10))
            root.append(label("Tick up to five. Only the ticked frames are sent; every screenshot stays "
                              "on this PC.", "meta", "small", wrap=True))
            flow = Gtk.FlowBox()
            flow.set_selection_mode(Gtk.SelectionMode.NONE)
            flow.set_min_children_per_line(1)
            flow.set_max_children_per_line(2)
            flow.set_column_spacing(8)
            flow.set_row_spacing(8)
            scroll = scrolled(flow)
            scroll.set_vexpand(True)
            scroll.set_min_content_height(220)

            def update_count() -> None:
                picked = sum(1 for v in chosen.values() if v)
                count_label.set_text(f"{picked} of 5 chosen" if picked else f"{len(shot_entries)} kept")
            for path, at in shot_entries:
                toggle = Gtk.ToggleButton()
                toggle.add_css_class("sessioncard")
                body = box(True, 4)
                try:
                    pic = Gtk.Picture.new_for_filename(path)
                    pic.set_content_fit(Gtk.ContentFit.COVER)
                    pic.set_size_request(240, 130)
                    body.append(pic)
                except Exception:  # noqa: BLE001
                    body.append(label(os.path.basename(path), "meta"))
                body.append(label(f"{clock_text(at)} into the session" if at >= 0 else os.path.basename(path),
                                  "meta", "small"))
                toggle.set_child(body)
                chosen[path] = False

                def on_toggle(btn, p=path) -> None:
                    if btn.get_active() and sum(1 for v in chosen.values() if v) >= 5:
                        btn.set_active(False)
                        msg.set_text("Five is the most one session can carry. Untick one to choose another.")
                        return
                    chosen[p] = bool(btn.get_active())
                    msg.set_text("")
                    update_count()
                toggle.connect("toggled", on_toggle)
                flow.append(toggle)
            update_count()
            root.append(scroll)
        else:
            root.append(margins(label("This session has no screenshots. The launcher takes them while a port "
                                      "runs; choose how often in Settings, Statistics.", "meta", wrap=True),
                                top=10))
        root.append(msg)
        buttons = box(False, 8)
        buttons.set_halign(Gtk.Align.END)
        buttons.append(button("Cancel", "ghost", win.close))

        def do_send(_b=None) -> None:
            selected = [(path, at) for path, at in shot_entries if chosen.get(path)]
            win.close()
            send(selected)

        send_btn = button("Share report", "primary", do_send)
        if shot_entries:
            base_update = update_count

            def labelled_update() -> None:
                base_update()
                picked = sum(1 for v in chosen.values() if v)
                send_btn.set_label("Share report" if not picked else
                                   f"Share {picked} screenshot{'s' if picked != 1 else ''}")
            update_count = labelled_update
            labelled_update()
        buttons.append(send_btn)
        root.append(buttons)
        win.set_child(root)
        win.present()

    def send(shots=None) -> None:
        share.set_sensitive(False)
        status.set_text("Sharing…")
        task = activity.start("Sharing session report", "Uploading the report and its screenshots…")

        def done(result) -> None:
            shared, message = result
            status.set_text(message)
            if shared:
                activity.complete(task, "Report shared")
            else:
                activity.fail(task, message)
            if not shared:
                share.set_sensitive(True)
            else:
                share.set_label("Shared")

        def failed(ex) -> None:
            activity.fail(task, str(ex))
            status.set_text("The board could not be reached: " + str(ex))
            share.set_sensitive(True)

        background(lambda: board.share_session(settings, report, shots), done, failed)

    share.connect("clicked", lambda _b: share_clicked())
    return back
