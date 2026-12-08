"""SessionWindow: one session report — the figures, the chart, the bands and Share."""

from __future__ import annotations

import datetime as _dt

from gi.repository import Gtk

from ..services import board, port_store, session_reports
from .chart import ChartSurface
from .widgets import (background, box, button, confirm, label, margins, scrolled, style_window,
                      fit_to_screen)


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


class SessionWindow(Gtk.Window):
    def __init__(self, app, settings, report: session_reports.SessionReport) -> None:
        super().__init__(application=app, title=f"{report.port_name} · session")
        style_window(self)
        fit_to_screen(self, 760, 820)
        self._settings = settings
        self._report = report

        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroll.set_vexpand(True)
        self.set_child(scroll)
        content = margins(box(True, 0), 22, 26, 22, 26)
        scroll.set_child(content)

        head = box(False, 10)
        title = label(report.port_name, "sessiontitle")
        title.set_hexpand(True)
        head.append(title)
        close = button("Close", "ghost", self.close)
        head.append(close)
        content.append(head)

        meta = (f"{session_when(report.started)} · played {duration_text(report.seconds)}"
                + (" · the whole session (shorter than two minutes)" if report.whole_session
                   else f" · {duration_text(report.measured_seconds)} measured after the first two minutes"))
        content.append(label(meta, "meta"))
        content.append(label(report.machine + (f" · {report.build}" if report.build else ""), "meta"))

        stats = Gtk.Grid(column_spacing=22, row_spacing=14)
        stats.set_margin_top(16)
        cells = [
            ("AVERAGE", f"{report.avg_fps:.1f} fps" if report.has_frames else "—"),
            ("MEDIAN", f"{report.median_fps:.1f} fps" if report.has_frames else "—"),
            ("5% LOW", f"{report.low5_fps:.1f} fps" if report.has_frames else "—"),
            ("1% LOW", f"{report.low1_fps:.1f} fps" if report.has_frames else "—"),
            ("FRAMES", f"{report.frames:,}" if report.frames else "—"),
            ("TIME PLAYED", duration_text(report.seconds)),
            ("PEAK MEMORY", f"{report.peak_working_set / (1 << 30):.1f} GB" if report.peak_working_set else "—"),
            ("PEAK RAM", f"{report.peak_ram_percent:.0f}%" if report.peak_ram_percent else "—"),
            ("PEAK VRAM", f"{report.peak_vram_gb:.1f} GB" if report.peak_vram_gb else "—"),
            ("AVERAGE CPU", f"{report.avg_cpu_percent:.0f}%" if report.avg_cpu_percent else "—"),
        ]
        for index, (key, value) in enumerate(cells):
            cell = box(True, 0)
            cell.append(label(value, "sessionv"))
            cell.append(label(key, "colhead"))
            stats.attach(cell, index % 5, index // 5, 1, 1)
        content.append(stats)

        if not report.has_frames:
            content.append(margins(label("This build did not print frame times, so only the time, memory and notes "
                                         "are here.", "meta"), top=10))

        if len(report.samples) > 1:
            content.append(margins(label("FRAME RATE OVER THE SESSION", "h2"), top=18))
            chart = ChartSurface(capacity=max(2, len(report.samples)),
                                 maximum=max(10.0, max(float(s.get("fps") or 0) for s in report.samples) * 1.1),
                                 height=150)
            for sample in report.samples:
                chart.add(float(sample.get("fps") or 0))
            content.append(margins(chart, top=6))

        if any(float(band.get("seconds") or 0) > 0 for band in report.bands):
            content.append(margins(label("TIME IN EACH FRAME-RATE BAND", "h2"), top=18))
            for band in report.bands:
                row = box(False, 10)
                name = label(str(band.get("label") or ""), "meta")
                name.set_size_request(52, -1)
                row.append(name)
                bar = Gtk.ProgressBar()
                bar.set_hexpand(True)
                bar.set_fraction(max(0.0, min(1.0, float(band.get("percent") or 0) / 100.0)))
                bar.set_text(f"{float(band.get('seconds') or 0):.0f} s · {float(band.get('percent') or 0):.1f}%")
                bar.set_show_text(True)
                row.append(bar)
                content.append(margins(row, top=3))

        if report.build_notes:
            content.append(margins(label("WHAT THE RUN REPORTED", "h2"), top=18))
            for note in report.build_notes:
                content.append(label("•  " + note, "meta", wrap=True))

        footer = box(False, 10)
        footer.append(margins(box(False, 0), top=0))
        self._status = label("", "meta", wrap=True)
        self._status.set_hexpand(True)
        self._share = button("Share to the Vice Board", "secondary", self._share_clicked)
        footer.append(self._status)
        footer.append(self._share)
        content.append(margins(footer, top=18))
        self.present()

    def _share_clicked(self, _button) -> None:
        # A port report is anonymous only. With sharing off there is no install for the board to
        # count, and nothing leaves the PC under a setting the player turned away from.
        if getattr(self._settings, "share_data", None) is not True:
            confirm(
                self, "Port reports are anonymous only",
                "Turn on anonymous sharing and send this one? It sends a random install id, this "
                "machine's hardware, the launcher version and the session's numbers. No account, "
                "name, file path or save.",
                "Turn on and share", self._turn_on_and_share)
            return
        self._send_session()

    def _turn_on_and_share(self, ok: bool) -> None:
        if not ok:
            return
        self._settings.share_data = True
        board.install_id(self._settings)
        port_store.save_settings(self._settings)
        board.start(self._settings)
        self._send_session()

    def _send_session(self) -> None:
        self._share.set_sensitive(False)
        self._status.set_text("Sharing…")

        def work():
            return board.share_session(self._settings, self._report)

        def done(result):
            ok, message = result
            self._status.set_text(message)
            if not ok:
                self._share.set_sensitive(True)

        def failed(ex):
            self._status.set_text("The board could not be reached: " + str(ex))
            self._share.set_sensitive(True)

        background(work, done, failed)
