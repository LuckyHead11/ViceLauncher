"""PortRow: one line of the ports rail — the model state and the widgets that show it.

The row is the same shape as the Windows rail: rank, the port with its chips, then the numbers
that matter underneath it. Not a wide table.
"""

from __future__ import annotations

import datetime as _dt
import math
from typing import Optional

try:
    import cairo
except ImportError:  # the AppImage may not carry pycairo; the accents fall back to a solid colour
    cairo = None
from gi.repository import GLib, Graphene, Gtk, PangoCairo

from ..model import READY_PHASES, Effort, PortState, fmt0, fmt1
from ..services import hails, recipe_store
from .chart import _rgb
from .widgets import box, chip, label

# rank, then everything else stacked (the two widths below)
UNKNOWN, CHECKING, CURRENT, AVAILABLE = "Unknown", "Checking", "Current", "Available"


def sized(w: Gtk.Widget, width: int) -> Gtk.Widget:
    if width > 0:
        w.set_size_request(width, -1)
    else:
        w.set_hexpand(True)
    return w


RANK_STOPS = {
    1: ((0.0, "#8A5A12"), (0.35, "#FFD36A"), (0.5, "#FFF4C9"), (0.7, "#E9A93C"), (1.0, "#8A5A12")),
    2: ((0.0, "#6E7278"), (0.35, "#C9CDD4"), (0.5, "#F4F6F8"), (0.7, "#A9AEB6"), (1.0, "#6E7278")),
    3: ((0.0, "#6B3A1A"), (0.35, "#C97B3A"), (0.5, "#F0B27A"), (0.7, "#B96B34"), (1.0, "#6B3A1A")),
}
LIGHT_RANK_STOPS = {
    1: ((0.0, "#6B4708"), (0.35, "#A06A14"), (0.5, "#8A5A12"), (0.7, "#A06A14"), (1.0, "#6B4708")),
    2: ((0.0, "#4F5358"), (0.35, "#70757D"), (0.5, "#5F6368"), (0.7, "#70757D"), (1.0, "#4F5358")),
    3: ((0.0, "#5A2E12"), (0.35, "#8B4513"), (0.5, "#6B3A1A"), (0.7, "#8B4513"), (1.0, "#5A2E12")),
}


class GoldRank(Gtk.Widget):
    """A rank numeral in its place's metal (GTK CSS cannot gradient letters)."""

    def __init__(self, text: str, place: int = 1) -> None:
        super().__init__()
        self._text = text
        from . import theme as _theme
        stops = RANK_STOPS if _theme.current_dark() else LIGHT_RANK_STOPS
        self._stops = stops.get(place, stops[1])
        self.add_css_class("goldrank")
        self.set_valign(Gtk.Align.CENTER)
        self.set_can_target(False)
        # Asking for the size in do_measure segfaults this GTK/PyGObject build, so the numeral
        # asks for the size of its own text once it is on screen and the CSS font is applied.
        self.connect("map", self._size_to_text)
        self.connect("notify::scale-factor", self._size_to_text)

    def _layout(self):
        return self.create_pango_layout(self._text)

    def _size_to_text(self, *_args) -> None:
        width, height = self._layout().get_pixel_size()
        if width > 0 and height > 0:
            self.set_size_request(width, height)

    def do_snapshot(self, snapshot) -> None:
        layout = self._layout()
        width, height = layout.get_pixel_size()
        if width <= 0 or height <= 0:
            return
        cr = snapshot.append_cairo(Graphene.Rect().init(0, 0, width, height))
        if cairo is None:
            cr.set_source_rgba(0.62, 0.48, 1.0, 1.0)
        else:
            grad = cairo.LinearGradient(0, 0, width, 0)
            for offset, colour in self._stops:
                red, green, blue = _rgb(colour)
                grad.add_color_stop_rgb(offset, red, green, blue)
            cr.set_source(grad)
        PangoCairo.show_layout(cr, layout)


class GoldRing(Gtk.Widget):
    """The furthest-along port's outline: a gold gradient with a glint travelling around it."""

    _STOPS = ((0.0, "#7A4E0E"), (0.32, "#E9A93C"), (0.5, "#FFF4C9"),
              (0.68, "#E9A93C"), (1.0, "#7A4E0E"))

    def __init__(self) -> None:
        super().__init__()
        self.set_can_target(False)
        self._phase = 0.0
        # The outline is static: no perpetual tick callback, so reduced-motion users and
        # long-running lists do not repaint every port row on every frame.
        self.queue_draw()

    def _tick(self, _widget, clock) -> bool:
        return False

    def do_snapshot(self, snapshot) -> None:
        width, height = self.get_width(), self.get_height()
        if width < 10 or height < 10:
            return
        cr = snapshot.append_cairo(Graphene.Rect().init(0, 0, width, height))
        angle = self._phase * 2 * math.pi
        reach = math.hypot(width, height) / 2
        dx, dy = math.cos(angle) * reach, math.sin(angle) * reach
        centre_x, centre_y = width / 2, height / 2
        # A wide, faint stroke first: its glow, then the outline itself over it.
        for line, alpha in ((5.0, 0.22), (1.5, 1.0)):
            if cairo is None:
                cr.set_source_rgba(0.913, 0.663, 0.235, alpha)
            else:
                grad = cairo.LinearGradient(centre_x - dx, centre_y - dy, centre_x + dx, centre_y + dy)
                for offset, colour in self._STOPS:
                    red, green, blue = _rgb(colour)
                    grad.add_color_stop_rgba(offset, red, green, blue, alpha)
                cr.set_source(grad)
            _rounded_path(cr, width, height, line / 2, 4.0)
            cr.set_line_width(line)
            cr.stroke()


def _rounded_path(cr, width: int, height: int, inset: float, radius: float) -> None:
    x0 = y0 = inset + 0.5
    x1 = width - inset - 0.5
    y1 = height - inset - 0.5
    cr.new_sub_path()
    cr.arc(x1 - radius, y0 + radius, radius, -math.pi / 2, 0)
    cr.arc(x1 - radius, y1 - radius, radius, 0, math.pi / 2)
    cr.arc(x0 + radius, y1 - radius, radius, math.pi / 2, math.pi)
    cr.arc(x0 + radius, y0 + radius, radius, math.pi, 3 * math.pi / 2)
    cr.close_path()


class PortRow:
    def __init__(self, effort: Effort, state: PortState, is_best: bool) -> None:
        self.effort = effort
        self.phase = state.phase
        self.is_best = is_best
        self.update_state = UNKNOWN
        self.checked_at: Optional[_dt.datetime] = None
        self.update_url: Optional[str] = None
        self.latest_ref: Optional[str] = None
        self.version_line = ""
        self.version_detail = ""
        self.rank = f"{effort.rank:02d}"
        self.size_text = "–"
        self.order = effort.rank
        self._build()
        self.refresh()

    # ---------------------------------------------------------------------------------- derived

    @property
    def name(self) -> str:
        return self.effort.name

    @property
    def needs_update(self) -> bool:
        return self.update_state == AVAILABLE

    @property
    def version_short(self) -> str:
        cut = self.version_line.find(" · ")
        return self.version_line[:cut] if cut > 0 else self.version_line

    @property
    def is_nvidia(self) -> bool:
        from ..services.score import _vendor_family
        return any(_vendor_family(g) == "NVIDIA" for g in self.effort.gpu)

    @property
    def is_amd(self) -> bool:
        from ..services.score import _vendor_family
        return any(_vendor_family(g) == "AMD" for g in self.effort.gpu)

    @property
    def is_intel(self) -> bool:
        from ..services.score import _vendor_family
        return any(_vendor_family(g) == "INTEL" for g in self.effort.gpu)

    @property
    def unsupported(self) -> bool:
        return not recipe_store.has_recipe(self.effort.id)

    @property
    def installed(self) -> bool:
        return self.phase in READY_PHASES

    def dot(self):
        if self.update_state == AVAILABLE and self.installed:
            return "warn", "Update available"
        if self.update_state == CHECKING:
            return "muted", "Checking for updates"
        return ("success", "Installed") if self.installed else ("danger", "Not installed")

    # ---------------------------------------------------------------------------------- widgets

    def _build(self) -> None:
        e = self.effort
        self.row = Gtk.ListBoxRow()
        self.row.port = self

        line = box(False, 0)
        line.set_size_request(-1, 54)

        rail = box(False, 0, "rail")
        rail.set_size_request(3, -1)
        line.append(rail)

        cells = box(False, 0)
        cells.set_hexpand(True)
        cells.set_margin_start(13)
        cells.set_margin_end(10)
        line.append(cells)
        # The bar sits over the row, so it costs no height and survives the card changing.
        overlay = Gtk.Overlay()
        overlay.set_child(line)
        self.install_bar = Gtk.ProgressBar()
        self.install_bar.add_css_class("thin")
        self.install_bar.set_valign(Gtk.Align.END)
        self.install_bar.set_visible(False)
        overlay.add_overlay(self.install_bar)
        self.gold = GoldRing()
        self.gold.set_visible(self.is_best)
        overlay.add_overlay(self.gold)
        self.row.set_child(overlay)

        self.rank_label = sized(label("", "mono", "muted", "tiny", selectable=False), 26)
        self.rank_label.set_valign(Gtk.Align.START)
        self.rank_label.set_margin_top(8)
        cells.append(self.rank_label)

        stack = sized(box(True, 3), -1)
        stack.set_valign(Gtk.Align.CENTER)
        cells.append(stack)

        top = box(False, 0)
        self.name_label = label(e.name, "semibold", ellipsize=True, selectable=False)
        self.name_label.set_hexpand(True)
        top.append(self.name_label)
        self.warn = label("\u26a0", "warn-text", "small", selectable=False)
        self.warn.set_margin_start(6)
        top.append(self.warn)
        self.update_chip = chip("UPDATE", "warn-text")
        self.update_chip.set_margin_start(6)
        top.append(self.update_chip)
        self.trend_label = label("", "success-text", "small", selectable=False)
        self.trend_label.set_margin_start(6)
        top.append(self.trend_label)
        top.append(label("FIT", "mono", "muted", "tiny", selectable=False))
        self.fit_label = label("", "mono12", selectable=False)
        top.append(self.fit_label)
        stack.append(top)

        bottom = box(False, 6)
        self.nv_chip = chip("NVIDIA", "nvidia-text")
        self.amd_chip = chip("AMD", "amd-text")
        self.intel_chip = chip("INTEL", "intel-text")
        self.linux_chip = chip("NATIVE LINUX", "accent-text")
        self.nuked_chip = chip("\u2623 NUKED", "danger-text")
        bottom.append(self.nv_chip)
        bottom.append(self.amd_chip)
        bottom.append(self.intel_chip)
        bottom.append(self.linux_chip)
        bottom.append(self.nuked_chip)
        self.pct_label = label("", "mono", "muted", selectable=False)
        bottom.append(self.pct_label)
        self.reviews_label = label("", "mono", "muted", "tiny", selectable=False)
        bottom.append(self.reviews_label)

        spacer = box(False)
        spacer.set_hexpand(True)
        bottom.append(spacer)
        stack.append(bottom)

    def refresh(self) -> None:
        e = self.effort
        runs = e.fps > 0 or e.playable >= 1 or e.from_hails

        self.rank_label.set_text(self.rank)
        self.update_chip.set_visible(self.needs_update)

        # The untested ladder, a retired port and old Build Watch-only ports carry a warning.
        buildwatch = bool(e.from_buildwatch and not e.from_portwatch)
        warned = bool(e.from_hails or e.retired or buildwatch)
        self.warn.set_visible(warned)
        if e.retired:
            self.warn.set_tooltip_text("No longer supported. Nothing was removed from your PC - "
                                       "the install is untouched.")
        elif buildwatch:
            self.warn.set_tooltip_text("From Build Watch - may be outdated. Build Watch has shut down, "
                                       "so this port's information may be outdated.")
        elif e.from_hails:
            self.warn.set_tooltip_text(hails.WARNING)
        else:
            self.warn.set_tooltip_text(None)

        self.nv_chip.set_visible(self.is_nvidia)
        self.amd_chip.set_visible(self.is_amd)
        self.intel_chip.set_visible(self.is_intel)
        self.linux_chip.set_visible(e.platform == "linux" or getattr(e, "linux_badge", False))
        self.nuked_chip.set_visible(bool(e.repo_gone))
        self.nuked_chip.set_tooltip_text(
            "The repository is gone. Change the repository link in Tools, or wait for an update."
            if e.repo_gone else None)

        if e.trend > 0:
            self.trend_label.set_text("▲")
            self.trend_label.remove_css_class("danger-text")
            self.trend_label.add_css_class("success-text")
            self.trend_label.set_tooltip_text("Further along than it was yesterday")
        elif e.trend < 0:
            self.trend_label.set_text("▼")
            self.trend_label.remove_css_class("success-text")
            self.trend_label.add_css_class("danger-text")
            self.trend_label.set_tooltip_text("Further behind than it was yesterday")
        else:
            self.trend_label.set_text("")
            self.trend_label.set_tooltip_text(None)

        self.fit_label.set_text(str(e.fit) if runs else "–")
        self.pct_label.set_visible(not buildwatch)
        self.pct_label.set_text("—" if (e.percent or 0) <= 0 else f"{fmt0(e.percent)}%")
        self.reviews_label.set_text(f"{e.board_reviews} rev" if e.board_reviews else "")
        self.reviews_label.set_tooltip_text("Reviews on the Vice Board" if e.board_reviews else None)

        # A port that is not installed keeps its name a shade greyer; there is no chip for it.
        if self.installed:
            self.name_label.remove_css_class("muted")
            self.name_label.set_tooltip_text(None)
        else:
            self.name_label.add_css_class("muted")
            self.name_label.set_tooltip_text("Not installed: the card below has Install")

    # ---------------------------------------------------------------------------------- updates

    def set_size(self, n: int) -> None:
        if n < 0:
            self.size_text = "–"
        elif n >= 1024 ** 3:
            self.size_text = f"{n / 1024 ** 3:.1f} GB"
        elif n >= 10 * 1024 ** 2:
            self.size_text = f"{fmt0(n / 1024 ** 2)} MB"
        else:
            self.size_text = f"{max(1, n // 1024)} KB"

    def set_rank(self, rank: int) -> None:
        self.rank = f"{rank:02d}"
        self.refresh()

    def set_checking(self) -> None:
        self.update_state = CHECKING
        self.checked_at = None
        self.version_line = self.version_detail = ""
        self.refresh()

    def set_update(self, needs: bool, url, latest, line: str, detail: str) -> None:
        self.update_state = AVAILABLE if needs else CURRENT
        self.checked_at = _dt.datetime.now(_dt.timezone.utc)
        self.update_url, self.latest_ref = url, latest
        self.version_line, self.version_detail = line, detail
        self.refresh()

    def set_unknown(self) -> None:
        self.update_state = UNKNOWN
        self.checked_at = _dt.datetime.now(_dt.timezone.utc)
        self.version_line = self.version_detail = ""
        self.refresh()

    def set_phase(self, phase: str) -> None:
        self.phase = phase
        self.refresh()

    def set_install_progress(self, active: bool, fraction: float, text: str = "") -> None:
        """The install's own bar on the row; cleared with active=False."""
        self.install_bar.set_visible(active)
        self.install_bar.set_fraction(max(0.0, min(1.0, fraction)))
        self.install_bar.set_tooltip_text(text if active else None)

    def update(self, state: PortState) -> None:
        self.phase = state.phase
        self.refresh()
