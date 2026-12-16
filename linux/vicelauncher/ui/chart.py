"""ChartSurface: a line chart in two modes — the last N live readings, and one whole session.

Strokes only: the page writes the labels, so this stays small and the two clients read alike.
"""

from __future__ import annotations

import math
from collections import deque
from typing import Iterable, List, Optional, Sequence, Tuple

from gi.repository import Gdk, Gtk


def _rgb(hex_color: str):
    rgba = Gdk.RGBA()
    rgba.parse(hex_color)
    return rgba.red, rgba.green, rgba.blue


def _alpha(hex_color: str, alpha: float):
    rgba = Gdk.RGBA()
    rgba.parse(hex_color)
    return rgba.red, rgba.green, rgba.blue, max(0.0, min(1.0, alpha))


class ChartSurface(Gtk.DrawingArea):
    def __init__(self, stroke: str = "#7B5CFF", grid: str = "#2A2F36", capacity: int = 90, maximum: float = 100,
                 height: int = 56) -> None:
        super().__init__()
        self.capacity = capacity
        self.maximum = maximum
        self.stroke = stroke
        self.grid = grid
        # Reference levels for a report: median is solid, average and the 1% low are dashed.
        self.reference = ""
        self.average = ""
        self.low = ""
        self._marks: Sequence[float] = ()
        self._points: List[Tuple[float, float]] = []
        self._at_max = 1.0
        self._median = 0.0
        self._average = 0.0
        self._low = 0.0
        self._values: deque = deque(maxlen=capacity)
        self.set_content_height(height)
        self.set_hexpand(True)
        self.set_draw_func(self._draw)

    def add(self, value: float) -> None:
        if self._points:
            self._points = []
        v = value if isinstance(value, (int, float)) and math.isfinite(value) else 0.0
        self._values.append(max(0.0, min(self.maximum, v)))
        self.queue_draw()

    def clear(self) -> None:
        self._values.clear()
        self._points = []
        self.queue_draw()

    def plot(self, points: Iterable[Tuple[float, float]], at_max: float,
             median: Optional[float] = None, average: Optional[float] = None, low: Optional[float] = None,
             marks: Optional[Sequence[float]] = None) -> None:
        """One session: readings in seconds, how long it ran, and its reference levels."""
        self._values.clear()
        self._points = sorted((float(at), max(0.0, float(value))) for at, value in points
                              if math.isfinite(float(at)) and math.isfinite(float(value)))
        self._at_max = max(1.0, float(at_max or 0))
        self._median = float(median or 0)
        self._average = float(average or 0)
        self._low = float(low or 0)
        self._marks = tuple(marks or ())
        self.queue_draw()

    def set_grid(self, grid: str) -> None:
        self.grid = grid
        self.queue_draw()

    def _draw(self, _area, cr, width: int, height: int) -> None:
        if width <= 1 or height <= 1:
            return
        gr, gg, gb = _rgb(self.grid)
        cr.set_source_rgb(gr, gg, gb)
        cr.set_line_width(1)
        cr.move_to(0, height - 0.5)
        cr.line_to(width, height - 0.5)
        if self._points:
            cr.move_to(0, 0.5)
            cr.line_to(width, 0.5)
        else:
            # Live cards get quarter lines so the scale is readable without axis text on the stroke.
            for i in (1, 2, 3):
                y = math.floor(height * i / 4) + 0.5
                cr.move_to(0, y)
                cr.line_to(width, y)
        cr.stroke()

        if self._points:
            self._draw_session(cr, width, height)
        else:
            self._draw_live(cr, width, height)

    # ------------------------------------------------------------------------------- session

    def _draw_session(self, cr, width: int, height: int) -> None:
        maximum = self.maximum if self.maximum > 0 else 1.0
        pts = [(max(0.0, min(1.0, at / self._at_max)) * width,
                height - 1 - max(0.0, min(1.0, value / maximum)) * (height - 2))
               for at, value in self._points]
        if len(pts) < 2:
            return

        r, g, b = _rgb(self.stroke)
        self._area(cr, pts, height, (r, g, b, 34 / 255))

        # Screenshots: a tick on the floor, so where a shot was taken is readable at a glance.
        if self._marks:
            cr.set_source_rgb(*_rgb(self.grid))
            cr.set_line_width(1)
            for mark in self._marks:
                x = max(0.0, min(1.0, float(mark) / self._at_max)) * width
                cr.move_to(x, height - 1)
                cr.line_to(x, height - 7)
            cr.stroke()

        apart = maximum * 0.005
        if self.reference and self._median > 0:
            self._level(cr, self.reference, self._median, maximum, width, height, (5, 3), 1.2, 0.95)
        if self.average and abs(self._average - self._median) > apart:
            self._level(cr, self.average, self._average, maximum, width, height, (2, 4), 1.0, 0.5)
        if self.low and abs(self._low - self._median) > apart and abs(self._low - self._average) > apart:
            self._level(cr, self.low, self._low, maximum, width, height, (6, 4), 1.0, 0.6)

        cr.move_to(*pts[0])
        for x, y in pts[1:]:
            cr.line_to(x, y)
        cr.set_source_rgb(r, g, b)
        cr.set_line_width(1.6)
        cr.set_line_join(1)  # round
        cr.stroke()

    @staticmethod
    def _level(cr, color: str, value: float, maximum: float, width: int, height: int,
               dashes: Tuple[int, int], line_width: float, alpha: float) -> None:
        y = height - 1 - max(0.0, min(1.0, value / maximum)) * (height - 2)
        cr.save()
        cr.set_dash(list(dashes))
        cr.set_source_rgba(*_alpha(color, alpha))
        cr.set_line_width(line_width)
        cr.move_to(0, y)
        cr.line_to(width, y)
        cr.stroke()
        cr.restore()

    # ---------------------------------------------------------------------------------- live

    def _draw_live(self, cr, width: int, height: int) -> None:
        values = list(self._values)
        if len(values) < 2:
            return
        maximum = self.maximum if self.maximum > 0 else 1.0
        # Fill the card while the history is still short, then compress to the last capacity readings.
        slots = max(1, min(self.capacity, len(values)))
        step = width / max(1, slots - 1)
        pts = [(i * step, height - max(0.0, min(1.0, v / maximum)) * height)
               for i, v in enumerate(values)]

        r, g, b = _rgb(self.stroke)
        self._area(cr, pts, height, (r, g, b, 38 / 255))

        cr.move_to(*pts[0])
        for x, y in pts[1:]:
            cr.line_to(x, y)
        cr.set_source_rgb(r, g, b)
        cr.set_line_width(1.6)
        cr.set_line_join(1)  # round
        cr.stroke()
        x, y = pts[-1]
        cr.arc(min(x, width - 2), y, 2.2, 0, 2 * math.pi)
        cr.set_source_rgb(r, g, b)
        cr.fill()

    @staticmethod
    def _area(cr, pts, height: int, color) -> None:
        cr.move_to(pts[0][0], height)
        for x, y in pts:
            cr.line_to(x, y)
        cr.line_to(pts[-1][0], height)
        cr.close_path()
        cr.set_source_rgba(*color)
        cr.fill()
