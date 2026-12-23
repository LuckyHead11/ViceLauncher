"""MainWindow: the sortable port table, the selected port's detail pane, install and launch."""

from __future__ import annotations

import collections
import datetime as _dt
import math
import os
import random
import re
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
from typing import Callable, Dict, List, Optional, Tuple

try:
    import cairo
except ImportError:  # the AppImage may not carry pycairo; selected bars fall back to a solid colour
    cairo = None
from gi.repository import Gdk, GLib, Gtk

from .. import VERSION, resource
from ..model import (Effort, FlagOption, GameFolderScan, PortState, Recipe, Rig, ago, christmas_active,
                     christmas_season_active, fmt0, fmt1,
                    fmt_playtime, looks_private, parse_utc, utc_iso,
                     utc_now)
from ..services import (activity, app_icon, app_updater, board, daily_trend, debug_log, diagnostics, error_reporter,
                        gamepad, repo_check, failure_classifier, flag_scanner, stars, fs_util, gamecheck,
                        portwatch, legacy_ports,
                        hardlinker, history,
                        install_engine, launcher, mods, paths, pending_notes, play_cache, port_store, prefs, proton,
                        recipe_store, reports, runners,
                        save_manager, saves, score, session_reports, shaders, star, steam_deck, system_info, toolchain,
                        update_checker)
from ..services.cancel import CancelToken, OperationCancelled
from ..services.install_engine import InstallEngine, InstallProgress
from ..services.notifier import Notifier
from ..services.port_store import RUNTIME_KEY
from . import theme
from . import padnav
from .app_update_window import AppUpdateWindow
from .console_window import ConsoleWindow
from .error_report_window import ErrorReportWindow
from .port_row import AVAILABLE, CHECKING, CURRENT, GoldRank, PortRow
from .runner_window import RunnerWindow
from .mods_view import ModsPage
from .migration_window import PortWatchMigrationWindow
from .install_queue_window import InstallQueueWindow
from .session_view import build_session_view, duration_text, fps_block, session_when


def _repo_web(url: str) -> str:
    """A repository as a web address: github owner/name, or host/owner/name on another forge."""
    url = (url or "").strip()
    if not url:
        return ""
    if "://" in url:
        return url
    parts = url.rstrip("/").split("/")
    return "https://" + url if len(parts) >= 3 and "." in parts[0] else "https://github.com/" + url


def _session_weighted(rows, pick) -> float:
    """A length-weighted average, so a short run cannot outvote a long one."""
    total = weight = 0.0
    for row in rows:
        value = pick(row)
        if not value or value <= 0:
            continue
        w = row.measured_seconds if row.measured_seconds > 0 else row.seconds
        if w <= 0:
            continue
        total += value * w
        weight += w
    return total / weight if weight else 0.0
from .settings_window import SettingsWindow
from .tools_window import ToolsWindow
from .whats_new_window import WhatsNewWindow
from .widgets import (Bar, FestiveLogo, PrimaryButton, WrapRow, background, box, button, check, confirm, copy_text, count_text,
                      divider, field_label,
                      fit_to_screen, inform, label, logo, margins, open_uri, scrolled, segmented, style_window,
                      text_view, ui)

RUNTIME_CHOICES = (("auto", "Auto"), ("proton", "Proton"), ("native", "Native"))

# Ports this launcher no longer supports. They are never removed from a PC.
RETIRED_PORTS = (("belobug-amd", "Belobug VIctory (AMD)"),)
QUESTION_RX = re.compile(r"\[[Yy]/[Nn]\]|\([yYnN]/[yYnN]\)|press any key|continue\?", re.I)


@dataclass
class LaunchAttempt:
    exit_code: int
    elapsed: float
    output: str


def _clear(container: Gtk.Widget) -> None:
    child = container.get_first_child()
    while child is not None:
        nxt = child.get_next_sibling()
        container.remove(child)
        child = nxt


class MainWindow(Gtk.ApplicationWindow):
    def __init__(self, app: Gtk.Application) -> None:
        super().__init__(application=app, title="ViceLauncher " + VERSION)
        style_window(self)
        fit_to_screen(self, 1240, 800)
        self.set_size_request(980, 520)

        self.settings = port_store.load_settings()
        self.deck_layout = (self.settings.deck_layout if self.settings.deck_layout is not None
                            else steam_deck.is_deck())
        self.rows: List[PortRow] = []
        self.row_of: Dict[Gtk.ListBoxRow, PortRow] = {}
        self.log: List[str] = []
        self.log_chars = 0
        self.flags: List[FlagOption] = []
        self.rig = Rig()
        self.scan: Optional[GameFolderScan] = None
        self.notifier: Optional[Notifier] = None
        self.app_release: Optional[app_updater.AppRelease] = None
        self.protons: Optional[List[proton.ProtonInstall]] = None

        self.options: Dict[str, str] = {}
        self.effort: Optional[Effort] = None
        self.row: Optional[PortRow] = None
        self.recipe: Optional[Recipe] = None
        self.state = PortState()
        self.install_cancel: Optional[CancelToken] = None
        self.run_cancel: Optional[CancelToken] = None
        self.busy = False
        self.running = False
        self.restoring = False
        self.installing_id: Optional[str] = None
        self.uninstalling_id: Optional[str] = None
        self._ports_task: Optional[int] = None
        self._ports_gen: int = 0
        self._prep_task: Optional[int] = None
        self._prep_status = ""
        self._activity_ui: Dict[int, dict] = {}
        self._activity_timer = 0
        self._activity_pending = False
        self._activity_expanded = False
        self.install_progress: Optional[InstallProgress] = None
        self.launch_owner: Optional[Effort] = None
        self.current_runner: Optional[launcher.Runner] = None
        self.current_plan: Optional[proton.LaunchPlan] = None
        self._session: Optional[session_reports.SessionRecorder] = None
        self._auto_minimised = False
        self._version_dropdown: Optional[Gtk.DropDown] = None
        self._version_choices: List[tuple] = []
        self._version_filling = False
        self._notes_shown = False
        self.ports_checking = False
        self.ports_checked = self.ports_outdated = self.ports_unknown = 0
        self.app_checked = False
        self.app_outdated = False
        self.list_note: Optional[str] = None
        self._tracker_error: str = ""
        self._play_retry = False
        self.auto_updating = False
        self.console: Optional[ConsoleWindow] = None
        self._mcp_server = None
        self._festive = christmas_active(self.settings)
        self._festive_season = christmas_season_active()
        self._snow_rng = random.Random(20261220)
        self._snowflakes: List[dict] = []
        self._snow_timer = 0
        self._snow_last = 0.0
        self.port_sizes: Dict[str, int] = {}
        self.sort_key = "fit"
        self.sort_desc = True
        self.sort_keys = ("fit", "speed", "graphics", "progress", "reviews")
        self._sort_filling = False
        self.show_incompatible = False
        self.log_visible = False

        self._queue: List[tuple] = []
        self._queue_lock = threading.Lock()
        self._check_timer = 0
        self._log_dirty = False

        # detail widgets (rebuilt with the detail pane)
        self.bar: Optional[Bar] = None
        self.phase_text: Optional[Gtk.Label] = None
        self.primary: Optional[PrimaryButton] = None
        self.cancel_button: Optional[Gtk.Button] = None
        self.uninstall_button: Optional[Gtk.Button] = None
        self.log_view: Optional[Gtk.TextView] = None
        self.log_scroll: Optional[Gtk.ScrolledWindow] = None
        self.log_toggle: Optional[Gtk.Button] = None
        self.copy_log_button: Optional[Gtk.Button] = None
        self.options_host: Optional[Gtk.Box] = None
        self.runtime_badge: Optional[Gtk.Label] = None
        self.prep: Optional[shaders.ShaderPrep] = None
        self.prep_button: Optional[Gtk.Button] = None
        self.tools_button: Optional[Gtk.Button] = None
        self.mods_button: Optional[Gtk.Button] = None
        self.install_all_button: Optional[Gtk.Button] = None
        self.update_all_button: Optional[Gtk.Button] = None
        self.runner_button: Optional[Gtk.Button] = None
        self.queued: List[str] = []
        self.update_queued: List[str] = []
        self._queue_window: Optional[InstallQueueWindow] = None
        self._queue_paused = False
        self._queue_stop = False
        self._manual_update_check = False
        self._queue_running = False

        self._build_chrome()
        self._apply_deck_layout()
        self._apply_motion()
        self._apply_decorations()
        self._update_sort_heads()
        activity.subscribe(self._activity_changed)

        GLib.timeout_add(120, self._flush_queue)
        GLib.timeout_add_seconds(30, lambda: (self._update_check_text(), True)[1])
        GLib.timeout_add_seconds(60, self._watch_festive_day)
        GLib.timeout_add(700, self._maybe_check_setup)
        self.connect("close-request", self._on_close)
        GLib.idle_add(self._loaded)
        self._pad = gamepad.Reader(self._pad_event, on_activity=self._pad_activity)
        self._pad.start()
        self.pad_bar.set_visible(False)

        # A real key or a moving mouse hands the UI back to them; a pad action brings the hints back.
        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", self._pad_key)
        self.add_controller(keys)
        motion = Gtk.EventControllerMotion()
        motion.connect("motion", self._pad_bar_idle)
        self.add_controller(motion)
        click = Gtk.GestureClick()
        click.connect("pressed", self._pad_bar_idle)
        self.add_controller(click)

        app = self.get_application()
        if app is not None:
            app.connect("window-added", self._watch_pad_window)
            for window in app.get_windows():
                self._watch_pad_window(app, window)
        self._apply_mcp()

    # ---------------------------------------------------------------------------------- gamepad

    def _watch_pad_window(self, _app, window) -> None:
        """A dialog also drops the pad ring when the keyboard or mouse takes over."""
        if window is self or getattr(window, "_pad_idle_watch", False):
            return
        window._pad_idle_watch = True

        def dialog_key(_controller, keyval, _keycode, _state):
            nav = (Gdk.KEY_Up, Gdk.KEY_Down, Gdk.KEY_Left, Gdk.KEY_Right,
                   Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_space, Gdk.KEY_Escape,
                   Gdk.KEY_Page_Up, Gdk.KEY_Page_Down)
            if self.deck_layout and self._pad.available() and keyval in nav:
                self._pad_show()
            else:
                self._pad_bar_idle()
            return False

        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", dialog_key)
        window.add_controller(keys)
        motion = Gtk.EventControllerMotion()
        motion.connect("motion", lambda *_: self._pad_bar_idle())
        window.add_controller(motion)
        click = Gtk.GestureClick()
        click.connect("pressed", lambda *_: self._pad_bar_idle())
        window.add_controller(click)

    def _pad_event(self, action: str) -> bool:
        GLib.idle_add(self._pad_action, action)
        return False

    def _pad_activity(self) -> None:
        """Any button, stick or trigger: bring the hints and the focus ring back."""
        GLib.idle_add(self._pad_show)

    def _pad_show(self) -> bool:
        runner = getattr(self, "current_runner", None)
        if getattr(self, "running", False) or (runner is not None and runner.proc is not None
                                                and runner.proc.poll() is None):
            return False
        if getattr(self, "pad_bar", None) is not None:
            self.pad_bar.set_visible(True)
        app = self.get_application()
        window = app.get_active_window() if app is not None else None
        if window is not None:
            window.add_css_class("pad-mode")
        return False

    def _pad_bar_idle(self, *_args) -> bool:
        """The keyboard or mouse took over: the pad hints and ring step aside until the pad moves again."""
        if getattr(self, "pad_bar", None) is not None:
            self.pad_bar.set_visible(False)
        app = self.get_application()
        if app is not None:
            for window in app.get_windows():
                window.remove_css_class("pad-mode")
        return False

    def _pad_key(self, _controller, keyval, _keycode, _state) -> bool:
        """Arrow keys and Enter from a keyboard or Steam Input navigate like the pad does."""
        self._pad_bar_idle()
        focus = self.get_focus()
        if isinstance(focus, (Gtk.Editable, Gtk.Range, Gtk.DropDown, Gtk.SpinButton)):
            return False
        nav = (Gdk.KEY_Up, Gdk.KEY_Down, Gdk.KEY_Left, Gdk.KEY_Right,
               Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_space, Gdk.KEY_Escape,
               Gdk.KEY_Page_Up, Gdk.KEY_Page_Down)
        # In Gaming Mode Steam Input can deliver the Deck's pad as keyboard events; the evdev
        # reader is usually hidden then, so a navigation key still shows the ring and hints.
        if self.deck_layout and self._pad.available() and keyval in nav:
            self._pad_show()
        app = self.get_application()
        window = (app.get_active_window() if app is not None else self) or self
        if keyval in (Gdk.KEY_Page_Up, Gdk.KEY_Page_Down):
            self._cycle_tab(-1 if keyval == Gdk.KEY_Page_Up else 1)
            return True
        if keyval in (Gdk.KEY_Up, Gdk.KEY_Down, Gdk.KEY_Left, Gdk.KEY_Right):
            action = {Gdk.KEY_Up: "up", Gdk.KEY_Down: "down",
                      Gdk.KEY_Left: "left", Gdk.KEY_Right: "right"}[keyval]
            padnav.navigate(window, action)
            return True
        if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_space):
            return padnav.navigate(window, "a")
        if keyval == Gdk.KEY_Escape:
            sessions = getattr(self, "session_stack", None)
            if (sessions is not None and self.stack.get_visible_child_name() == "sessions"
                    and sessions.get_visible_child_name() == "detail"):
                self._back_to_sessions()
                return True
            if window is self:
                if self.stack.get_visible_child_name() == "ports":
                    self.pad_back()
                    return True
                if self.stack.get_visible_child_name() != "play":
                    self.stack.set_visible_child_name("play")
                    return True
                return False
            padnav.navigate(window, "b")
            return True
        return False

    def _pad_action(self, action: str) -> bool:
        """A controller action goes to the active window, so dialogs are navigated too."""
        # While a port runs, the pad belongs to the game: Steam Input sends it there, and this
        # reader must not move the launcher behind the game window.
        runner = getattr(self, "current_runner", None)
        if getattr(self, "running", False) or (runner is not None and runner.proc is not None
                                                and runner.proc.poll() is None):
            return False
        if action == "back":
            action = "b"
        self._pad_show()
        app = self.get_application()
        window = app.get_active_window() if app is not None else None
        if window is None:
            return False
        if window is not self:
            padnav.navigate(window, action)
            return False

        if action in ("lb", "rb"):
            self._cycle_tab(-1 if action == "lb" else 1)
            return False
        if action == "start":
            self.stack.set_visible_child_name("settings")
            return False
        if action == "b":
            sessions = getattr(self, "session_stack", None)
            if (sessions is not None and self.stack.get_visible_child_name() == "sessions"
                    and sessions.get_visible_child_name() == "detail"):
                self._back_to_sessions()
            else:
                self.pad_back()
            return False
        if window.get_focus() is None:
            page = self.stack.get_visible_child()
            if page is not None:
                page.child_focus(Gtk.DirectionType.TAB_FORWARD)
        padnav.navigate(window, action)
        return False

    def _cycle_tab(self, step: int) -> None:
        names = ["play", "ports", "mods", "sessions", "settings"]
        current = self.stack.get_visible_child_name()
        index = names.index(current) if current in names else 0
        self.stack.set_visible_child_name(names[(index + step) % len(names)])

    # ================================================================================== chrome

    def _build_chrome(self) -> None:
        header = Gtk.HeaderBar()
        self.tab_host = box(False, 0, "tabbar")
        self.tab_host.set_halign(Gtk.Align.CENTER)
        self.tab_host.set_valign(Gtk.Align.FILL)
        header.set_title_widget(self.tab_host)
        brand = box(False, 0)
        brand.set_valign(Gtk.Align.CENTER)
        self._brand_logo = FestiveLogo(24, self._festive)
        brand.append(self._brand_logo)
        names = box(False, 5)
        names.set_margin_start(10)
        names.set_valign(Gtk.Align.CENTER)
        v = label("VICE", "brand")
        v.set_valign(Gtk.Align.CENTER)
        names.append(v)
        sub = label("LAUNCHER", "brand-sub")
        sub.set_valign(Gtk.Align.CENTER)
        names.append(sub)
        brand.append(names)
        header.pack_start(brand)

        self.install_all_button = button("Install all", "ghost", self._install_all_clicked)
        self.update_all_button = button("Update all", "ghost", self._update_all_clicked,
                                        "Check for updates, then update every installed port one after another")
        self.runner_button = button("+ Runner", "ghost", self._add_runner_clicked)

        self.refresh_button = button("Refresh", "ghost", self._refresh_clicked)
        self.settings_button = button("Settings", "ghost", self._settings_clicked)
        self.suggest_button = button("Suggest", "ghost", self._suggest_clicked,
                                     "Suggest a feature, a fix or a port, in your browser")
        self.app_update_button = button("Update app", "secondary", self._app_update_clicked)
        self.app_update_button.set_visible(False)
        self.app_update_button.set_margin_end(8)
        check_host = box(True, 4)
        check_host.set_size_request(170, -1)
        check_host.set_valign(Gtk.Align.CENTER)
        check_host.set_margin_end(14)
        self.check_text = label("", "meta", "small", xalign=1, ellipsize=True)
        self.check_bar = Bar("thin")
        self.check_bar.set_visible(False)
        check_host.append(self.check_text)
        check_host.append(self.check_bar.widget)
        header.pack_end(self.app_update_button)
        header.pack_end(check_host)
        # The string lights are a non-interactive overlay across the top bar, clear of the tabs.
        title_layer = Gtk.Overlay()
        title_layer.set_child(header)
        self._header_festive = Gtk.DrawingArea()
        self._header_festive.set_hexpand(True)
        self._header_festive.set_vexpand(True)
        self._header_festive.set_halign(Gtk.Align.FILL)
        self._header_festive.set_valign(Gtk.Align.FILL)
        self._header_festive.set_can_target(False)
        self._header_festive.set_visible(self._festive)
        self._header_festive.set_draw_func(self._draw_festive_lights)
        title_layer.add_overlay(self._header_festive)
        self.set_titlebar(title_layer)

        root = box(True)
        content_overlay = Gtk.Overlay()
        content_overlay.set_child(root)
        self._snow_layer = Gtk.DrawingArea()
        self._snow_layer.set_hexpand(True)
        self._snow_layer.set_vexpand(True)
        self._snow_layer.set_halign(Gtk.Align.FILL)
        self._snow_layer.set_valign(Gtk.Align.FILL)
        self._snow_layer.set_can_target(False)
        self._snow_layer.set_visible(self._festive)
        self._snow_layer.set_draw_func(self._draw_festive_snow)
        content_overlay.add_overlay(self._snow_layer)
        self.set_child(content_overlay)

        table = box(True, 0, "tablehead")
        table.set_size_request(344, -1)
        table.set_hexpand(False)

        # Header: ALL PORTS with the count, then the compact inline actions on the right.
        header = box(True, 0)
        margins(header, left=16, right=10, top=4, bottom=0)
        head_line = box(False, 8)
        head_line.append(label("ALL PORTS", "colhead"))
        spacer = box(False)
        spacer.set_hexpand(True)
        head_line.append(spacer)
        self.port_count = label("", "mono", "muted", xalign=1.0)
        head_line.append(self.port_count)
        header.append(head_line)

        actions = box(False, 6)
        actions.set_halign(Gtk.Align.END)
        for extra in (self.refresh_button, self.install_all_button, self.update_all_button, self.runner_button):
            extra.add_css_class("railtool")
            extra.set_hexpand(False)
            child = extra.get_child()
            if isinstance(child, Gtk.Label):
                child.set_xalign(0.5)
            actions.append(extra)
        header.append(actions)
        table.append(header)

        # Search row.
        find = box(False, 8)
        margins(find, left=14, right=14, top=4, bottom=2)
        self.search_box = Gtk.Entry()
        self.search_box.add_css_class("railsearch")
        self.search_box.set_placeholder_text("Search ports")
        self.search_box.set_hexpand(True)
        self.search_box.set_tooltip_text("Search by port name or repository")
        try:
            self.search_box.update_property([Gtk.AccessibleProperty.LABEL], ["Search ports"])
        except Exception:  # noqa: BLE001
            pass
        self.search_box.connect("changed", lambda *_: self._apply_filter())
        find.append(self.search_box)
        table.append(find)

        # Quick filters.
        controls = box(False, 8)
        margins(controls, left=14, right=10, top=6, bottom=2)
        self.filter_key = "all"
        self.filter_switch = segmented(("All", "Installed", "Update", "Custom"), 0,
                                       self._filter_changed)
        self.filter_switch.set_halign(Gtk.Align.START)
        controls.append(self.filter_switch)
        table.append(controls)

        # Sort row: the same five text headers as Windows, with the filter note at the right.
        sort_row = box(False, 4)
        margins(sort_row, left=14, right=10, top=4, bottom=2)
        sort_row.append(label("SORT", "colhead"))
        self.sort_buttons = {}
        titles = {"fit": "FIT", "speed": "SPEED", "graphics": "GRAPHICS",
                  "progress": "PROGRESS", "reviews": "REVIEWS"}
        for key, title in titles.items():
            sort_btn = button(title, "ghost", lambda _b, k=key: self._sort_head_clicked(k))
            sort_btn.add_css_class("sortable")
            sort_btn.set_hexpand(False)
            self.sort_buttons[key] = sort_btn
            sort_row.append(sort_btn)
        self.filter_note = label("", "meta", "small", xalign=1.0, ellipsize=True)
        self.filter_note.set_hexpand(True)
        sort_row.append(self.filter_note)
        table.append(sort_row)
        self._update_sort_heads()

        # Compatibility switch keeps its own row below the sort heads.
        incompat_row = box(False, 8)
        margins(incompat_row, left=14, right=10, top=2, bottom=2)
        self.incompat_check = check("Show incompatible", False, self._show_incompat_changed)
        self.incompat_check.add_css_class("railcheck")
        self.incompat_check.set_tooltip_text("Also show builds made for another GPU vendor")
        self.incompat_check.set_halign(Gtk.Align.START)
        incompat_row.append(self.incompat_check)
        table.append(incompat_row)

        self.port_list = Gtk.ListBox()
        self.port_list.add_css_class("ports")
        self.port_list.set_selection_mode(Gtk.SelectionMode.SINGLE)
        # A single click only selects. Starting the download on a click made every row a Play button.
        self.port_list.set_activate_on_single_click(False)
        self.port_list.set_sort_func(lambda a, b: self.row_of[a].order - self.row_of[b].order
                                     if a in self.row_of and b in self.row_of else 0)
        self.port_list.connect("row-selected", self._row_selected)
        self.port_list.connect("row-activated", self._row_activated)
        list_scroll = scrolled(self.port_list)
        list_scroll.set_vexpand(True)
        margins(list_scroll, left=0, right=0)
        table.append(list_scroll)

        self.detail = margins(box(True, 0), 16, 28, 24, 28)
        self.detail_scroll = scrolled(self.detail, h=True)
        self.detail_scroll.set_vexpand(True)
        self.detail_scroll.set_hexpand(True)
        self._narrow_body = None
        GLib.timeout_add(350, self._watch_detail_width)

        rail_body = box(False, 0)
        rail_body.set_vexpand(True)
        rail_body.append(table)
        vline = box(True, 0, "vdivider")
        vline.set_size_request(1, -1)
        rail_body.append(vline)
        rail_body.append(self.detail_scroll)

        self.stack = Gtk.Stack()
        self.stack.set_vexpand(True)
        self.stack.set_hhomogeneous(False)
        self.stack.set_vhomogeneous(False)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack.set_transition_duration(140)
        self.stack.add_titled(self._build_play_page(), "play", "PLAY")
        self.stack.add_titled(rail_body, "ports", "PORTS")
        self.mods_page = ModsPage(self.settings, on_changed=self._update_actions)
        self.stack.add_titled(self.mods_page, "mods", "MODS")
        self.stack.add_titled(self._build_sessions_page(), "sessions", "STATISTICS")
        self.stack.add_titled(self._build_settings_page(), "settings", "SETTINGS")

        self._tab_buttons = {}
        self._tab_lines = {}
        self._tab_widths = {}
        self._tab_gen = {}
        self._tab_hovered = set()
        self._active_tab_name = None
        for name, title in (("play", "PLAY"), ("ports", "PORTS"), ("mods", "MODS"),
                            ("sessions", "STATISTICS"), ("settings", "SETTINGS")):
            btn = self._make_tab_button(name, title)
            self._tab_buttons[name] = btn
            self.tab_host.append(btn)
        self.stack.connect("notify::visible-child-name", self._tab_changed)
        start = self.settings.start_tab if self.settings.start_tab in ("play", "ports") else "play"
        self.stack.set_visible_child_name(start)
        self._sync_tab_buttons(start)
        root.append(self.stack)

        # App-wide task bar: every install, update, uninstall, mod change and check reports here.
        self.activity_panel = box(True, 0, "activitypanel")
        self.activity_panel.set_visible(False)
        self.activity_head = box(False, 0)
        activity_head = self.activity_head
        self.activity_summary = label("", "colhead")
        self.activity_summary.set_hexpand(True)
        self.activity_percent = label("", "mono", "muted", "small", xalign=1)
        self.activity_percent.set_margin_end(8)
        self.activity_toggle = button("Expand", "ghost", self._toggle_activity,
                                      "Show or hide the individual tasks")
        activity_head.append(self.activity_summary)
        activity_head.append(self.activity_percent)
        activity_head.append(self.activity_toggle)
        self.activity_panel.append(activity_head)
        self.activity_overall = Bar("bar4")
        self.activity_overall.widget.set_visible(False)
        self.activity_panel.append(margins(self.activity_overall.widget, top=3, bottom=2))
        self.activity_rows_host = box(True, 0)
        self.activity_scroll = Gtk.ScrolledWindow()
        self.activity_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.activity_scroll.set_propagate_natural_height(True)
        self.activity_scroll.set_max_content_height(150)
        self.activity_scroll.set_visible(False)
        self.activity_scroll.set_child(self.activity_rows_host)
        self.activity_panel.append(self.activity_scroll)
        root.append(self.activity_panel)

        # Controller hints: shown only when a joystick answers, so the letters mean something.
        self.pad_bar = box(False, 0, "padbar")
        self.pad_bar.set_halign(Gtk.Align.CENTER)
        for glyph, text, css_class in (
                ("A", "Select", "pad-badge-a"), ("B", "Back", "pad-badge-b"),
                ("X", "Press", "pad-badge-x"), ("Y", "Next", "pad-badge-y"),
                ("LB RB", "Tabs", ""), ("START", "Settings", ""),
                ("STICK D-PAD", "Move", ""), ("LT RT R-STICK", "Scroll", "")):
            item = box(False, 6, "padhint")
            badge = label(glyph, "padbadge")
            if css_class:
                badge.add_css_class(css_class)
            item.append(badge)
            item.append(label(text, "meta"))
            self.pad_bar.append(item)
        self.pad_bar.set_visible(False)
        root.append(self.pad_bar)

        status = box(False, 0, "statusbar")
        self.status_text = label("", "meta", ellipsize=True)
        self.status_text.set_hexpand(True)
        self.status_text.set_margin_end(140)
        status.append(self.status_text)
        status.append(button("Suggest", "ghost", self._suggest_clicked,
                             "Suggest a feature, a fix or a port, in your browser"))
        status.append(button("Star on GitHub", "star", lambda: open_uri(self, star.URL),
                             "If it has done well for you, a star helps other people find it"))
        self.tracker_text = label("", "mono", "muted", "tiny", xalign=1)
        status.append(self.tracker_text)
        root.append(status)


    # ---------------------------------------------------------------------------------- festive

    @staticmethod
    def _rgb(hex_color: str):
        rgba = Gdk.RGBA()
        rgba.parse(hex_color)
        return rgba.red, rgba.green, rgba.blue

    def _draw_festive_lights(self, _area, cr, w: int, h: int) -> None:
        if not self._festive or w < 140 or h < 12:
            return
        pal = theme.palette()
        r, g, b = self._rgb(pal["muted"])
        cr.set_line_cap(1)
        cr.set_line_join(1)
        cr.set_line_width(1.0)
        cr.set_source_rgba(r, g, b, 0.42)

        def cord_y(x: float) -> float:
            return 4.4 + 1.25 * math.sin(x / 46.0 + 0.35)

        cr.move_to(0.0, cord_y(0.0))
        for x in range(4, w + 4, 4):
            cr.line_to(float(x), cord_y(float(x)))
        cr.stroke()
        colors = (pal["xmas_red"], pal["xmas_gold"], pal["xmas_green"])
        for i, x in enumerate(range(22, max(23, w - 10), 42)):
            y = cord_y(float(x)) + 4.1
            rr, gg, bb = self._rgb(colors[i % len(colors)])
            cr.arc(float(x), y, 2.25, 0.0, 2.0 * math.pi)
            cr.set_source_rgba(rr, gg, bb, 0.92)
            cr.fill()
            cr.arc(float(x) - 0.65, y - 0.75, 0.65, 0.0, 2.0 * math.pi)
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.35)
            cr.fill()

    def _ensure_snowflakes(self, h: int) -> None:
        if self._snowflakes or h < 20:
            return
        rng = self._snow_rng
        for _ in range(22):
            self._snowflakes.append({
                "x": rng.random(), "y": rng.uniform(-h * 0.25, h * 0.9),
                "r": rng.uniform(3.0, 7.0), "vy": rng.uniform(24.0, 55.0),
                "sway": rng.uniform(8.0, 26.0), "phase": rng.uniform(0.0, 2.0 * math.pi),
                "sway_speed": rng.uniform(0.8, 1.8), "angle": rng.uniform(0.0, 2.0 * math.pi),
                "spin": rng.uniform(-1.2, 1.2), "alpha": rng.uniform(0.75, 1.15),
            })

    def _draw_festive_snow(self, _area, cr, w: int, h: int) -> None:
        if not self._festive or w < 160 or h < 120:
            return
        self._ensure_snowflakes(h)
        pal = theme.palette()
        r, g, b = self._rgb(pal["xmas_snow"])
        base_alpha = 0.22 if theme.is_dark() else 0.17
        scale = max(0.82, min(1.22, w / 1320.0))
        cr.set_line_width(1.05)
        cr.set_line_cap(1)
        for flake in self._snowflakes:
            cx = w * flake["x"] + math.sin(flake["phase"]) * flake["sway"] * scale
            cy = flake["y"]
            if cy < -12.0 or cy > h + 12.0:
                continue
            rad = flake["r"] * scale
            cr.save()
            cr.translate(cx, cy)
            cr.rotate(flake["angle"])
            cr.set_source_rgba(r, g, b, base_alpha * flake["alpha"])
            for arm in range(3):
                ang = math.pi * arm / 3.0
                dx, dy = math.cos(ang) * rad, math.sin(ang) * rad
                cr.move_to(-dx, -dy)
                cr.line_to(dx, dy)
                for sign in (-1.0, 1.0):
                    bx, by = sign * dx * 0.56, sign * dy * 0.56
                    for branch in (-1.0, 1.0):
                        ba = ang + branch * 0.72
                        cr.move_to(bx, by)
                        cr.line_to(bx + sign * math.cos(ba) * rad * 0.28,
                                   by + sign * math.sin(ba) * rad * 0.28)
            cr.stroke()
            cr.restore()

    def _tick_snow(self) -> bool:
        if not self._festive or getattr(self.settings, "reduced_motion", False):
            self._snow_timer = 0
            return False
        layer = getattr(self, "_snow_layer", None)
        if layer is None:
            self._snow_timer = 0
            return False
        now = time.monotonic()
        dt = min(0.08, max(0.0, now - self._snow_last))
        self._snow_last = now
        h = layer.get_height()
        if h < 20:
            return True
        self._ensure_snowflakes(h)
        rng = self._snow_rng
        for flake in self._snowflakes:
            flake["y"] += flake["vy"] * dt
            flake["phase"] += flake["sway_speed"] * dt
            flake["angle"] += flake["spin"] * dt
            if flake["y"] > h + flake["r"] + 8.0:
                flake["y"] = -flake["r"] - rng.uniform(0.0, 28.0)
                flake["x"] = rng.random()
                flake["phase"] = rng.uniform(0.0, 2.0 * math.pi)
                flake["sway"] = rng.uniform(8.0, 26.0)
                flake["sway_speed"] = rng.uniform(0.8, 1.8)
                flake["spin"] = rng.uniform(-1.2, 1.2)
        layer.queue_draw()
        return True

    def _sync_snow_motion(self) -> None:
        active = bool(self._festive and not getattr(self.settings, "reduced_motion", False))
        if active:
            if not self._snow_timer:
                self._snow_last = time.monotonic()
                self._snow_timer = GLib.timeout_add(33, self._tick_snow)
        elif self._snow_timer:
            GLib.source_remove(self._snow_timer)
            self._snow_timer = 0

    def _apply_decorations(self) -> None:
        self._festive_season = christmas_season_active()
        self._festive = christmas_active(self.settings)
        logo_widget = getattr(self, "_brand_logo", None)
        if logo_widget is not None:
            logo_widget.set_festive(self._festive)
        for attr in ("_header_festive", "_snow_layer"):
            layer = getattr(self, attr, None)
            if layer is not None:
                layer.set_visible(self._festive)
                layer.queue_draw()
        for line in getattr(self, "_tab_lines", {}).values():
            line.queue_draw()
        settings_win = getattr(self, "settings_window", None)
        if settings_win is not None:
            settings_win.refresh_festive_season()
        app_icon.sync_app_icon(self._festive)
        self._sync_snow_motion()

    def _apply_motion(self) -> None:
        reduced = bool(getattr(self.settings, "reduced_motion", False))
        transition = Gtk.StackTransitionType.NONE if reduced else Gtk.StackTransitionType.CROSSFADE
        duration = 0 if reduced else 140
        stack = getattr(self, "stack", None)
        if stack is not None:
            stack.set_transition_type(transition)
            stack.set_transition_duration(duration)
        session_stack = getattr(self, "session_stack", None)
        if session_stack is not None:
            session_stack.set_transition_type(transition)
            session_stack.set_transition_duration(duration)
        if reduced:
            self.add_css_class("reduce-motion")
            for key, line in getattr(self, "_tab_lines", {}).items():
                active = key == getattr(self, "_active_tab_name", None)
                target = 44.0 if active else (32.0 if key in self._tab_hovered else 26.0)
                self._tab_gen[key] = self._tab_gen.get(key, 0) + 1
                self._tab_widths[key] = target
                line.set_size_request(int(round(target)), 4)
                line.queue_draw()
        else:
            self.remove_css_class("reduce-motion")
        self._sync_snow_motion()

    def _watch_festive_day(self) -> bool:
        if christmas_season_active() != self._festive_season:
            self._apply_decorations()
        return True

    # ---------------------------------------------------------------------------------- play & tabs

    def _make_tab_button(self, name: str, title: str) -> Gtk.ToggleButton:
        btn = Gtk.ToggleButton()
        btn.add_css_class("tab")
        btn.set_cursor(Gdk.Cursor.new_from_name("pointer"))
        btn.set_size_request(94, 44)
        overlay = Gtk.Overlay()
        content = box(True, 0)
        content.set_halign(Gtk.Align.CENTER)
        content.set_valign(Gtk.Align.CENTER)
        lbl = label(title, "tablabel", xalign=0.5, selectable=False)
        lbl.set_halign(Gtk.Align.CENTER)
        content.append(lbl)
        line = Gtk.DrawingArea()
        line.set_content_height(4)
        line.set_size_request(26, 4)
        line.set_halign(Gtk.Align.CENTER)
        line.set_valign(Gtk.Align.CENTER)
        line.set_draw_func(lambda area, cr, w, h, n=name: self._draw_tab_line(area, cr, w, h, n))
        content.append(margins(line, top=5))
        self._tab_lines[name] = line
        overlay.set_child(content)
        btn.set_child(overlay)
        btn.connect("clicked", lambda _b, n=name: self._tab_clicked(n))
        motion = Gtk.EventControllerMotion()
        motion.connect("enter", lambda _c, _x, _y, n=name: self._tab_hover(n, True))
        motion.connect("leave", lambda _c, n=name: self._tab_hover(n, False))
        btn.add_controller(motion)
        return btn

    def _draw_tab_line(self, _area, cr, w: int, h: int, name: str) -> None:
        btn = self._tab_buttons.get(name)
        active = bool(btn is not None and btn.get_active())
        hovered = name in self._tab_hovered
        radius = max(0.5, h / 2.0)
        cr.new_sub_path()
        cr.arc(w - radius, h / 2.0, radius, -math.pi / 2, math.pi / 2)
        cr.arc(radius, h / 2.0, radius, math.pi / 2, 3 * math.pi / 2)
        cr.close_path()
        palette = theme.palette()
        if active:
            if cairo is not None:
                fixed = 52.0
                x0 = (w - fixed) / 2.0
                grad = cairo.LinearGradient(x0, 0, x0 + fixed, 0)
                for stop in palette["outline_xmas" if self._festive else "outline"]:
                    hex_color, pct = stop.rsplit(" ", 1)
                    rgba = Gdk.RGBA()
                    rgba.parse(hex_color)
                    grad.add_color_stop_rgb(float(pct.rstrip("%")) / 100.0, rgba.red, rgba.green, rgba.blue)
                cr.set_source(grad)
            else:
                solid = theme.color("accent")
                cr.set_source_rgba(solid.red, solid.green, solid.blue, 1.0)
        else:
            grey = theme.color("tab")
            cr.set_source_rgba(grey.red, grey.green, grey.blue, 0.85 if hovered else 0.55)
        cr.fill()

    def _tab_hover(self, name: str, hovered: bool) -> None:
        if hovered:
            self._tab_hovered.add(name)
        else:
            self._tab_hovered.discard(name)
        line = self._tab_lines.get(name)
        if line is not None:
            line.queue_draw()
        btn = self._tab_buttons.get(name)
        target = 44.0 if btn is not None and btn.get_active() else (32.0 if hovered else 26.0)
        self._animate_tab_line(name, target, duration_ms=150)

    def _animate_tab_line(self, name: str, target: float, duration_ms: int = 170,
                          overshoot: bool = False) -> None:
        line = self._tab_lines.get(name)
        btn = self._tab_buttons.get(name)
        if line is None or btn is None:
            return
        if getattr(self.settings, "reduced_motion", False):
            self._tab_gen[name] = self._tab_gen.get(name, 0) + 1
            self._tab_widths[name] = target
            line.set_size_request(int(round(target)), 4)
            line.queue_draw()
            return
        current = float(self._tab_widths.get(name, 44.0 if btn.get_active() else 26.0))
        start = min(current, 26.0) if overshoot else current
        self._tab_widths[name] = target
        if abs(start - target) < 0.01 and not overshoot:
            line.set_size_request(int(round(target)), 4)
            line.queue_draw()
            return
        gen = self._tab_gen.get(name, 0) + 1
        self._tab_gen[name] = gen
        started = time.monotonic()

        def tick() -> bool:
            if self._tab_gen.get(name) != gen:
                return False
            t = min(1.0, (time.monotonic() - started) * 1000.0 / max(1, duration_ms))
            if overshoot:
                c1 = 1.70158
                ease = 1.0 + (c1 + 1.0) * (t - 1.0) ** 3 + c1 * (t - 1.0) ** 2
            else:
                ease = 1.0 - (1.0 - t) ** 3
            width = start + (target - start) * ease
            line.set_size_request(max(4, int(round(width))), 4)
            line.queue_draw()
            if t >= 1.0:
                line.set_size_request(int(round(target)), 4)
                line.queue_draw()
                self._tab_widths[name] = target
                return False
            return True

        GLib.timeout_add(15, tick)

    def _tab_clicked(self, name: str) -> None:
        if self.stack.get_visible_child_name() != name:
            self.stack.set_visible_child_name(name)
        else:
            self._sync_tab_buttons(name, click_name=name)

    def _sync_tab_buttons(self, name: str, click_name: Optional[str] = None) -> None:
        previous = getattr(self, "_active_tab_name", None)
        self._active_tab_name = name
        for key, btn in getattr(self, "_tab_buttons", {}).items():
            active = key == name
            if btn.get_active() != active:
                btn.set_active(active)
                line = getattr(self, "_tab_lines", {}).get(key)
                if line is not None:
                    line.queue_draw()
            target = 44.0 if active else (32.0 if key in self._tab_hovered else 26.0)
            overshoot = active and (key == click_name or (previous is not None and previous != name))
            self._animate_tab_line(key, target, overshoot=overshoot)

    def _tab_changed(self, stack, _p) -> None:
        name = stack.get_visible_child_name() or "play"
        if name not in ("play", "ports", "mods", "sessions", "settings"):
            return
        self._sync_tab_buttons(name)
        self.settings.last_tab = name
        port_store.save_settings(self.settings)
        if name == "play":
            self._refresh_play()
        elif name == "mods":
            self.mods_page.refresh()
        elif name == "sessions":
            self.refresh_sessions()

    def _build_play_page(self) -> Gtk.Widget:
        page = box(True, 0, "playpage")
        page.set_vexpand(True)
        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroll.set_vexpand(True)
        page.append(scroll)

        inner = margins(box(True, 0), 22, 44, 28, 44)
        inner.set_halign(Gtk.Align.FILL)
        scroll.set_child(inner)

        # the port on the button, with the numbers beside it
        hero = box(False, 28, "playhero", "card")
        left = box(True, 0)
        left.set_hexpand(True)
        left.set_valign(Gtk.Align.CENTER)
        self.play_eyebrow = label("LAST PLAYED", "playeyebrow")
        self.play_title = label("", "playtitle")
        self.play_status = label("", "meta")
        self.play_hint = label("", "meta", "small", wrap=True)
        left.append(self.play_eyebrow)
        left.append(margins(self.play_title, top=8))
        left.append(margins(self.play_status, top=8))
        actions = box(False, 0)
        actions.set_halign(Gtk.Align.START)
        self.play_button = PrimaryButton("Play", self._play_primary, big=True)
        actions.append(self.play_button.widget)
        self.play_repo = self._repo_button()
        actions.append(margins(self.play_repo, left=10))
        left.append(margins(actions, top=20))
        left.append(margins(self.play_hint, top=12))
        hero.append(left)

        right = box(True, 14)
        right.set_size_request(330, -1)
        right.set_valign(Gtk.Align.CENTER)
        top_row = box(False, 30)
        self.stat_fit = self._hero_stat(top_row, "FIT FOR THIS PC")
        self.stat_board = self._hero_stat(top_row, "BOARD RATING")
        bottom_row = box(False, 30)
        self.stat_last = self._hero_stat(bottom_row, "LAST PLAYED")
        self.stat_playtime = self._hero_stat(bottom_row, "PLAYTIME")
        right.append(top_row)
        right.append(bottom_row)
        hero.append(right)
        inner.append(hero)

        # four ports, one click each
        qh = box(False, 0)
        qtitle = label("QUICK PLAY", "h2")
        qtitle.set_hexpand(True)
        qh.append(qtitle)
        qh.append(label("One click opens the port, with its install state and every action.", "meta", "tiny"))
        inner.append(margins(qh, top=18))
        self.quick_grid = box(False, 10)
        inner.append(margins(self.quick_grid, top=8))

        # what changed in the launcher
        self.whats_new_section = box(True, 0)
        nh = box(False, 0)
        ntitle = label("WHAT'S NEW", "h2")
        ntitle.set_hexpand(True)
        nh.append(ntitle)
        nh.append(button("All releases \u2197", "ghost", self._all_releases))
        self.whats_new_section.append(nh)
        self.whats_new_card = box(True, 0, "card")
        self.whats_new_list = box(True, 0)
        self.whats_new_card.append(self.whats_new_list)
        self.whats_new_section.append(margins(self.whats_new_card, top=8))
        self.whats_new_section.set_visible(False)

        # the board, and who is gaining players
        mid = box(False, 12)
        chart = box(True, 0, "chartcard")
        chart.set_hexpand(True)
        ch = box(False, 0)
        ch.append(label("VICE BOARD \u00b7 LAST 48 HOURS", "colhead"))
        self.activity_line = label("reading the board\u2026", "meta", "tiny", xalign=1)
        self.activity_line.set_hexpand(True)
        ch.append(self.activity_line)
        self.board_button = button("Vice Board \u2197", "star",
                                   lambda: open_uri(self, board.WEBSITE),
                                   "Who is in each port right now, and what people said about how it ran")
        self.board_button.add_css_class("smallbtn")
        self.board_button.set_margin_start(8)
        ch.append(self.board_button)
        chart.append(ch)
        self.activity_area = Gtk.DrawingArea()
        self.activity_area.set_content_height(104)
        self.activity_area.set_tooltip_text(
            "Vice Board activity over the last 48 hours: online and playing. The summary is beside the heading.")
        self.activity_area.set_draw_func(self._draw_activity)
        chart.append(margins(self.activity_area, top=10))
        legend = box(False, 14)
        legend.append(label("\u25cf Online", "accent-text", "small"))
        legend.append(label("\u2500 Playing", "small"))
        legend.append(label("48 h ago \u2192 now", "meta", "small"))
        chart.append(margins(legend, top=6))
        mid.append(chart)

        trend_card = box(True, 0, "chartcard")
        trend_card.set_size_request(300, -1)
        trend_card.append(label("TRENDING \u00b7 LAST 24 HOURS", "colhead"))
        self.trending_box = box(True, 2)
        trend_card.append(margins(self.trending_box, top=8))
        mid.append(trend_card)
        inner.append(margins(mid, top=18))

        # what changed in the launcher, under the board
        inner.append(margins(self.whats_new_section, top=18))

        # the last few ports, for when the hero moved on
        inner.append(margins(label("RECENTLY PLAYED", "h2"), top=18))
        self.recent_tiles = box(False, 10)
        inner.append(margins(self.recent_tiles, top=8))
        return page

    def _repo_button(self, url: str = "") -> Gtk.Button:
        """A GitHub mark and label, opening the port's own repository."""
        b = Gtk.Button()
        b.add_css_class("secondary")
        content = box(False, 7)
        icon = resource("github.svg")
        if os.path.isfile(icon):
            image = Gtk.Image.new_from_file(icon)
            image.set_pixel_size(16)
            content.append(image)
        content.append(label("GitHub", "semibold", "small", selectable=False))
        b.set_child(content)
        b.set_tooltip_text("Open this port's repository on GitHub")
        b.connect("clicked", lambda _b: open_uri(self, url) if url else self._play_repo())
        return b

    def _repo_url(self, row) -> str:
        if row is None:
            return ""
        url = ""
        try:
            url = recipe_store.load(row.effort.id).web_url
        except Exception:  # noqa: BLE001 - a broken recipe keeps the effort's own link
            pass
        url = (url or row.effort.repo or "").strip()
        return _repo_web(url)

    def _play_repo(self) -> None:
        url = self._repo_url(getattr(self, "_play_row", None))
        if url:
            open_uri(self, url)

    @staticmethod
    def _hero_stat(host: Gtk.Box, caption: str) -> Gtk.Label:
        cell = box(True, 2)
        cell.set_hexpand(True)
        value = label("\u2014", "herovalue")
        cell.append(value)
        cell.append(label(caption, "colhead"))
        host.append(cell)
        return value

    def _load_history(self) -> None:
        if getattr(self, "_history_at", 0) and time.time() - self._history_at < 60:
            return
        if getattr(self, "_history_busy", False):
            return
        self._history_busy = True

        def work():
            return board.history(self.settings, 48)

        def done(data):
            self._history_busy = False
            self._history_at = time.time()
            self.history = data
            if not data:
                self.activity_line.set_text("the board cannot be reached right now")
                return
            online = data.get("online") or []
            playing = data.get("playing") or []
            last = next((v for v in reversed(online) if v is not None), 0)
            live = next((v for v in reversed(playing) if v is not None), 0)
            peak = max([v for v in online if v is not None] or [0])
            self.activity_line.set_text(f"{last} online   \u00b7   {live} playing   \u00b7   peak {peak}")
            self.activity_area.queue_draw()
            self._build_trending(data)
        background(work, done)


    def _build_trending(self, data) -> None:
        child = self.trending_box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.trending_box.remove(child)
            child = nxt

        step = int(data.get("step") or 900)
        back = max(1, 24 * 3600 // step)
        rising = []
        for port in data.get("ports") or []:
            values = port.get("playing") or []
            last = next((i for i in range(len(values) - 1, -1, -1) if values[i] is not None), -1)
            if last < 0:
                continue
            prior = max(0, last - back)
            while prior > 0 and values[prior] is None:
                prior -= 1
            now = values[last]
            before = values[prior] if values[prior] is not None else now
            if now - before > 0:
                rising.append((now - before, now, port.get("name") or port.get("id"), port.get("id")))
        rising.sort(reverse=True)
        rising = rising[:3]
        self._trending = rising
        self._trending_ids = [item[3] for item in rising]
        if hasattr(self, "quick_grid"):
            self._build_quick_play()

        if not rising:
            self.trending_box.append(label("No port is gaining players over the last day.", "meta", "tiny"))
            return

        for delta, now, name, pid in rising:
            b = Gtk.Button()
            b.add_css_class("ghost")
            line = box(False, 12)
            nm = label(name, "semibold", ellipsize=True, max_chars=28, selectable=False)
            nm.set_hexpand(True)
            line.append(nm)
            line.append(label(f"+{delta} playing   \u00b7   {now} now", "mono", "success-text", "tiny",
                              selectable=False))
            b.set_child(line)
            b.connect("clicked", lambda _b, pid=pid: self._open_trending(pid))
            self.trending_box.append(b)

    def _open_in_ports(self, row) -> None:
        """A Play tile is a way into the port, not a blind install: show it in the Ports list,
        where the install state, the Install/Play button and everything else are visible."""
        if row is None:
            return
        if self.search_box.get_text():
            self.search_box.set_text("")
        self.filter_key = "all"
        first = self.filter_switch.get_first_child()
        if first is not None:
            first.set_active(True)
        if self._compat_hidden(row) and not self.show_incompatible:
            self.incompat_check.set_active(True)
        self._apply_filter()
        self.port_list.select_row(row.row)
        row.row.grab_focus()
        self.stack.set_visible_child_name("ports")

    def _open_trending(self, pid: str) -> None:
        self._open_in_ports(self._play_row_by(pid))

    def _draw_activity(self, area, cr, width: int, height: int) -> None:
        data = getattr(self, "history", None)
        if not data:
            return
        online = data.get("online") or []
        playing = data.get("playing") or []
        if len(online) < 2:
            return
        peak = max(4, max([v for v in online if v is not None] or [0]))

        cr.set_line_width(1)
        cr.set_source_rgba(1, 1, 1, 0.06)
        for i in (1, 2):
            y = height * i / 3
            cr.move_to(0, y)
            cr.line_to(width, y)
            cr.stroke()

        palette = theme.palette()

        def rgba(hex_colour: str):
            c = Gdk.RGBA()
            c.parse(hex_colour)
            return c.red, c.green, c.blue

        for values, colour, thickness in ((online, rgba(palette["chart1"]), 1.6),
                                          (playing, rgba(palette["chart2"]), 1.2)):
            cr.set_source_rgb(*colour)
            cr.set_line_width(thickness)
            started = False
            for i, value in enumerate(values):
                if value is None:
                    started = False
                    continue
                x = i / (len(values) - 1) * width
                y = height - 4 - value / peak * (height - 8)
                if not started:
                    cr.move_to(x, y)
                    started = True
                else:
                    cr.line_to(x, y)
            cr.stroke()

    def _play_row_by(self, pid: Optional[str]):
        if not pid:
            return None
        return next((r for r in self.rows if r.effort.id == pid), None)

    def _refresh_play(self) -> None:
        if not hasattr(self, "play_title"):
            return
        recent = list(self.settings.recent_ports or [])
        primary = self._play_row_by(recent[0]) if recent else None
        if primary is not None and self._compat_hidden(primary):
            primary = None
        if primary is None:
            visible = [r for r in self.rows if not self._compat_hidden(r)]
            installed = [r for r in visible if r.installed]
            pool = installed or visible
            primary = max(pool, key=lambda r: (r.effort.fit, r.effort.percent), default=None)
        if primary is None:
            self._play_retry = False
            if self._tracker_error:
                self.play_eyebrow.set_text("PORTWATCH UNAVAILABLE")
                self.play_title.set_text("Could not read PortWatch")
                self.play_status.set_text("Check your connection, then press Retry.")
                self.play_hint.set_text(self._tracker_error)
                self.play_button.button.set_label("Retry")
                self.play_button.button.set_sensitive(True)
                self.stat_fit.set_text("\u2014")
                self.stat_board.set_text("\u2014")
                self.stat_last.set_text("\u2014")
                self.stat_playtime.set_text("\u2014")
                self._play_row = None
                self._play_retry = True
                self.play_repo.set_visible(False)
                self._build_quick_play()
                self._build_recent_tiles(None)
            else:
                cached = play_cache.load()
                if cached is not None:
                    self._render_cached_play(cached)
                else:
                    self.play_eyebrow.set_text("NO PORTS YET")
                    self.play_title.set_text("Reading the trackers")
                    self.play_status.set_text("The list appears here as soon as it arrives.")
                    self.play_hint.set_text("")
                    self.play_button.button.set_label("Play")
                    self.play_button.button.set_sensitive(False)
                    self.stat_fit.set_text("\u2014")
                    self.stat_board.set_text("\u2014")
                    self.stat_last.set_text("\u2014")
                    self.stat_playtime.set_text("\u2014")
                    self._play_row = None
                    self.play_repo.set_visible(False)
                    self._build_quick_play()
                    self._build_recent_tiles(None)
            self._load_history()
            self._load_release_notes()
            return

        self._load_history()
        e = primary.effort
        state = port_store.load_state(self.settings, e.id)
        self._play_row = primary
        self._play_retry = False
        self.play_button.button.set_sensitive(True)

        last = recent[0] if recent else None
        self.play_eyebrow.set_text("LAST PLAYED" if last == e.id else
                                   ("READY TO PLAY" if primary.installed else "RECOMMENDED FOR YOUR PC"))
        self.play_title.set_text(e.name)

        facts = ["Installed" if state.is_ready else "Not installed"]
        if e.percent > 0:
            facts.append(f"{e.percent:0.0f}% built")
        if e.board_verdict > 0:
            facts.append(f"{e.board_verdict:0.1f} on the board")
        if e.board_reviews > 0:
            facts.append(f"{e.board_reviews} reviews")
        self.play_status.set_text("   \u00b7   ".join(facts))

        can_run = primary.installed
        self.play_button.button.set_label(("Play " if can_run else "Install ") + e.name)
        self.play_hint.set_text("Starts with the flags the port's own documentation gives. Settings and saves stay put."
                                if can_run else
                                "Installs into your ports folder and links the game files, never copies them.")
        self.stat_fit.set_text(f"{e.fit} / 100" if e.fit > 0 else "\u2014")
        self.stat_board.set_text(f"{e.board_verdict:0.1f} / 5" if e.board_verdict > 0 else "\u2014")
        self.stat_last.set_text("never" if not state.last_run_utc else ago(parse_utc(state.last_run_utc)))
        self.stat_playtime.set_text(fmt_playtime(state.playtime_seconds))
        self.play_repo.set_visible(bool(self._repo_url(primary)))

        self._build_quick_play()
        self._build_recent_tiles(e.id)
        self._save_play_cache(e)
        self._load_release_notes()

    def _render_cached_play(self, cached: dict) -> None:
        """Draw the last front screen while the tracker is read; the fresh one replaces it."""
        self.play_eyebrow.set_text(cached.get("eyebrow") or "")
        self.play_title.set_text(cached.get("title") or "")
        self.play_status.set_text(cached.get("status") or "")
        self.play_hint.set_text(cached.get("hint") or "")
        self.play_button.button.set_label(cached.get("button") or "Play")
        cached_port = cached.get("port") or ""
        state = port_store.load_state(self.settings, cached_port) if cached_port else None
        installed = bool(state is not None and state.is_ready)
        if installed and (cached.get("button") or "").startswith("Install "):
            self.play_button.button.set_label("Play " + (cached.get("title") or cached_port))
        self.play_button.button.set_sensitive(False)
        self.stat_fit.set_text(cached.get("fit") or "\u2014")
        self.stat_board.set_text(cached.get("board") or "\u2014")
        self.stat_last.set_text(cached.get("last") or "\u2014")
        self.stat_playtime.set_text(cached.get("playtime") or "\u2014")
        self.play_repo.set_visible(False)
        self._play_row = None
        self._build_quick_play()
        self._build_recent_tiles(None)

    def _save_play_cache(self, effort) -> None:
        try:
            play_cache.save({
                "port": effort.id,
                "eyebrow": self.play_eyebrow.get_text(),
                "title": self.play_title.get_text(),
                "status": self.play_status.get_text(),
                "hint": self.play_hint.get_text(),
                "button": self.play_button.button.get_label() or "",
                "fit": self.stat_fit.get_text(),
                "board": self.stat_board.get_text(),
                "last": self.stat_last.get_text(),
                "playtime": self.stat_playtime.get_text(),
                "repo": self.play_repo.get_visible(),
            })
        except Exception:  # noqa: BLE001 - the cache must never break the screen
            pass

    def _build_quick_play(self) -> None:
        """Four single-click tiles: continue, best fit, pinned, trending, then whichever fits."""
        if not hasattr(self, "quick_grid"):
            return
        child = self.quick_grid.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.quick_grid.remove(child)
            child = nxt

        used = set()
        tiles = []
        usable = [r for r in self.rows
                  if not self._compat_hidden(r)
                  and (recipe_store.has_recipe(r.effort.id) or (r.effort.repo or "").strip())]

        def take(kicker: str, row) -> None:
            if row is None or row.effort.id in used:
                return
            used.add(row.effort.id)
            tiles.append((kicker, row))

        take("BEST FOR YOUR PC", next((r for r in sorted(usable, key=lambda r: r.effort.fit, reverse=True)
                                       if r.effort.id not in used and r.installed
                                       and r is not getattr(self, "_play_row", None)), None)
             or next((r for r in sorted(usable, key=lambda r: r.effort.fit, reverse=True)
                      if r.effort.id not in used and r is not getattr(self, "_play_row", None)), None))
        pinned = self._play_row_by(self.settings.favorite_port)
        take("PINNED", pinned if pinned in usable and pinned is not getattr(self, "_play_row", None) else None)
        take("TRENDING NOW", next((self._play_row_by(pid) for pid in getattr(self, "_trending_ids", [])
                                   if self._play_row_by(pid) in usable), None))
        for row in sorted(usable, key=lambda r: (r.installed, r.effort.fit), reverse=True):
            if len(tiles) >= 4:
                break
            if row is getattr(self, "_play_row", None):
                continue
            take("MORE TO PLAY", row if row.effort.id not in used else None)

        if not tiles:
            self.quick_grid.append(label("No ports yet. They appear here once the trackers answer.",
                                         "meta", "small", wrap=True))
            return
        for kicker, row in tiles:
            tile = self._quick_tile(kicker, row)
            tile.set_hexpand(True)
            self.quick_grid.append(tile)

    def _quick_tile(self, kicker: str, row, width: int = 0):
        state = port_store.load_state(self.settings, row.effort.id)
        trend = next((t for t in getattr(self, "_trending", []) if t[3] == row.effort.id), None)
        meta = ("Installed" if state.is_ready else "Not installed")
        if row.effort.fit > 0:
            meta += f"   \u00b7   fit {row.effort.fit}"
        if trend is not None:
            meta += f"   \u00b7   +{trend[0]} playing"

        content = box(True, 0)
        content.append(label(kicker, "colhead", "tiny", selectable=False))
        content.append(margins(label(row.effort.name, "quickname", ellipsize=True, max_chars=24,
                                     selectable=False), top=5))
        content.append(margins(label(meta, "meta", "tiny", ellipsize=True, max_chars=34,
                                     selectable=False), top=3))
        content.append(margins(label("Open in Ports", "accent-text", "semibold", selectable=False), top=9))

        button = Gtk.Button()
        button.add_css_class("quicktile")
        if width:
            button.set_size_request(width, -1)
        button.set_child(content)
        button.set_tooltip_text("Open " + row.effort.name + " in the ports list: install state and every action")
        button.connect("clicked", lambda _b, r=row: self._open_in_ports(r))
        return button

    def _build_recent_tiles(self, primary_id) -> None:
        if not hasattr(self, "recent_tiles"):
            return
        child = self.recent_tiles.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.recent_tiles.remove(child)
            child = nxt

        rows = []
        for pid in self.settings.recent_ports or []:
            if pid == primary_id:
                continue
            row = self._play_row_by(pid)
            if row is not None and not self._compat_hidden(row) \
                    and (recipe_store.has_recipe(pid) or (row.effort.repo or "").strip()):
                rows.append(row)
            if len(rows) == 3:
                break
        if not rows:
            self.recent_tiles.append(label("Nothing else yet. Play another port and it lands here.",
                                           "meta", "small", wrap=True))
            return
        for row in rows:
            self.recent_tiles.append(self._quick_tile("RECENT", row, width=220))

    def _all_releases(self) -> None:
        from ..services import release_notes
        open_uri(self, release_notes.ALL_URL)

    def _load_release_notes(self) -> None:
        if time.time() - getattr(self, "_notes_at", 0) < 1800:
            return
        self._notes_at = time.time()
        from ..services import release_notes

        def failed(_ex) -> None:
            if hasattr(self, "whats_new_section"):
                self.whats_new_section.set_visible(False)
        background(release_notes.get, self._build_whats_new, failed)

    def _build_whats_new(self, notes) -> None:
        if not hasattr(self, "whats_new_list"):
            return
        child = self.whats_new_list.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.whats_new_list.remove(child)
            child = nxt
        if not notes:
            self.whats_new_section.set_visible(False)
            return
        self.whats_new_section.set_visible(True)

        for index, note in enumerate(list(notes)[:4]):
            row = box(True, 0, "releaserow")
            head = Gtk.Button()
            head.add_css_class("releasehead")
            line = box(False, 12)
            line.append(label(note.tag, "mono", "accent-text", "small", selectable=False))
            title = label(note.name, "semibold", ellipsize=True, max_chars=70, selectable=False)
            title.set_hexpand(True)
            line.append(title)
            when = parse_utc(note.published)
            line.append(label(when.strftime("%d %b %Y") if when else "", "meta", "tiny", selectable=False))
            head.set_child(line)

            body = box(True, 4)
            from . import markdown_view
            body.append(markdown_view.view(note.body or "No release notes were published."))
            link = button("Open on GitHub \u2197", "ghost", lambda n=note: open_uri(self, n.url))
            link.set_halign(Gtk.Align.START)
            body.append(link)

            revealer = Gtk.Revealer()
            revealer.set_child(body)
            revealer.set_reveal_child(index == 0)
            head.connect("clicked", lambda _b, r=revealer: r.set_reveal_child(not r.get_reveal_child()))
            row.append(head)
            row.append(revealer)
            self.whats_new_list.append(row)

    def _play_primary(self) -> None:
        row = getattr(self, "_play_row", None)
        if row is None:
            if getattr(self, "_play_retry", False):
                self.load_ports(True, False)
            else:
                self.stack.set_visible_child_name("ports")
            return
        self._play_port(row)

    def _play_port(self, row) -> None:
        if self.port_list.get_selected_row() is not row.row:
            self.port_list.select_row(row.row)
        self._select(row)
        self._primary_install_or_launch()

    def _note_run(self, pid: str) -> None:
        recent = [x for x in (self.settings.recent_ports or []) if x != pid]
        recent.insert(0, pid)
        self.settings.recent_ports = recent[:4]
        port_store.save_settings(self.settings)
        self._refresh_play()

    def _toggle_favorite(self, pid: str) -> None:
        self.settings.favorite_port = None if self.settings.favorite_port == pid else pid
        port_store.save_settings(self.settings)
        self.build_detail()
        self._refresh_play()

    # ---------------------------------------------------------------------------------- sessions

    def _build_sessions_page(self) -> Gtk.Widget:
        page = box(True, 0, "sessionspage")
        # The list and one report live in the same tab: Back returns to the cards, as on Windows.
        self.session_stack = Gtk.Stack()
        self.session_stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.session_stack.set_transition_duration(140)
        self.session_stack.set_vexpand(True)
        page.append(self.session_stack)

        home = Gtk.ScrolledWindow()
        home.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        home.set_vexpand(True)
        self.session_stack.add_named(home, "list")
        inner = margins(box(True, 0), 26, 30, 30, 26)
        home.set_child(inner)

        head = box(False, 10)
        title = label("PLAY HISTORY", "colhead")
        title.set_hexpand(True)
        head.append(title)
        inner.append(head)
        inner.append(margins(label("Statistics", "sessiontitle"), top=4))
        self.session_hint = label("Reading the sessions…", "meta", wrap=True)
        inner.append(margins(self.session_hint, top=5))

        # One row of filters drives the summary and the cards together.
        filters = box(False, 12)
        self._session_ports: List[Optional[str]] = [None]
        self._session_filter_busy = False
        port_field = box(True, 4)
        port_field.append(label("PORT", "colhead"))
        self.session_filter = Gtk.DropDown.new_from_strings(["All ports"])
        self.session_filter.connect("notify::selected", lambda *_: self._session_filter_changed())
        port_field.append(self.session_filter)
        filters.append(port_field)

        range_field = box(True, 4)
        range_field.append(label("RANGE", "colhead"))
        self.session_range = Gtk.DropDown.new_from_strings(
            ["All time", "Last 90 days", "Last 30 days", "Last 7 days"])
        self.session_range.set_selected(0)
        self.session_range.connect("notify::selected", lambda *_: self._session_filter_changed())
        range_field.append(self.session_range)
        filters.append(range_field)

        sort_field = box(True, 4)
        sort_field.append(label("SORT", "colhead"))
        self.session_sort = Gtk.DropDown.new_from_strings(
            ["Newest first", "Best average", "Best 1% low", "Longest run"])
        self.session_sort.set_selected(0)
        self.session_sort.connect("notify::selected", lambda *_: self._session_filter_changed())
        sort_field.append(self.session_sort)
        filters.append(sort_field)
        inner.append(margins(filters, top=12))

        inner.append(self._session_summary_widget())
        self.session_ports_box = box(True, 0)
        inner.append(margins(self.session_ports_box, top=10, bottom=6))
        inner.append(margins(divider(), top=12, bottom=2))

        self.session_list = Gtk.FlowBox()
        self.session_list.set_selection_mode(Gtk.SelectionMode.NONE)
        self.session_list.set_min_children_per_line(1)
        self.session_list.set_homogeneous(True)
        self.session_list.set_column_spacing(12)
        self.session_list.set_row_spacing(12)
        self.session_list.set_valign(Gtk.Align.START)
        inner.append(margins(self.session_list, top=12))

        empty = box(True, 8, "card")
        empty.append(label("No sessions yet", "h1"))
        empty.append(margins(label("Press Play on any port. When it closes, its frame times, the time in each "
                                   "band, its memory and the build's own notes are kept here.", "meta", wrap=True),
                             top=5))
        empty_button = button("Open Ports", "secondary", lambda: self.stack.set_visible_child_name("ports"))
        empty_button.set_halign(Gtk.Align.START)
        empty.append(margins(empty_button, top=8))
        self._session_empty = empty
        inner.append(margins(empty, top=8, bottom=12))

        no_port = box(True, 8, "card")
        no_port.append(label("No sessions for this port yet", "h1"))
        no_port.append(margins(label("Play it once, or pick another port above.", "meta", wrap=True), top=5))
        no_port_button = button("Open Ports", "secondary", lambda: self.stack.set_visible_child_name("ports"))
        no_port_button.set_halign(Gtk.Align.START)
        no_port.append(margins(no_port_button, top=8))
        no_port.set_visible(False)
        self._session_empty_port = no_port
        inner.append(margins(no_port, top=8, bottom=12))

        self.session_detail_scroll = Gtk.ScrolledWindow()
        self.session_detail_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.session_detail_scroll.set_vexpand(True)
        self.session_stack.add_named(self.session_detail_scroll, "detail")
        self.session_detail = margins(box(True, 0), 26, 30, 30, 26)
        self.session_detail_scroll.set_child(self.session_detail)

        self._session_card_focus: Optional[Gtk.Widget] = None
        self._apply_session_columns()
        return page

    def _session_summary_widget(self) -> Gtk.Widget:
        """Runs, time, weighted fps and 1% low, and ports: the figures the filters select."""
        outer = box(True, 0, "summarycard")
        outer.set_hexpand(True)
        card = box(False, 26)
        outer.append(card)
        self._session_summary_labels: Dict[str, Gtk.Label] = {}
        for key, title, cls in (("runs", "RUNS", "accent"), ("time", "TIME PLAYED", "blue"),
                                ("avg", "AVERAGE FPS", "accent"), ("low", "WEIGHTED 1% LOW", "amber"),
                                ("ports", "PORTS", "dim")):
            cell = box(True, 2)
            value = label("-", "sessionv", cls)
            cell.append(value)
            cell.append(label(title, "colhead"))
            card.append(cell)
            self._session_summary_labels[key] = value
        self.session_summary_card = margins(outer, top=12, bottom=2)
        return self.session_summary_card

    def _render_session_ports(self, shown) -> None:
        """Which port runs best on this PC, from the runs in range; a row filters to it."""
        if not hasattr(self, "session_ports_box"):
            return
        _clear(self.session_ports_box)
        groups: Dict[str, list] = {}
        for report in shown:
            groups.setdefault(report.port_id, []).append(report)
        if len(groups) < 2:
            self.session_ports_box.set_visible(False)
            return
        self.session_ports_box.set_visible(True)
        self.session_ports_box.append(label("PORTS ON THIS PC", "colhead"))
        table = box(True, 0, "card")
        self.session_ports_box.append(margins(table, top=6))

        def row(cells, on_click=None, header=False) -> Gtk.Widget:
            if on_click is not None:
                host = Gtk.Button()
                host.add_css_class("ghost")
                host.connect("clicked", lambda *_: on_click())
            else:
                host = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
            inner = box(False, 8)
            inner.set_hexpand(True)
            widths = (0, 48, 66, 66, 92, 66)
            for index, text in enumerate(cells):
                text_label = label(text, "colhead" if header else "sessionfact", ellipsize=True,
                                   selectable=on_click is None)
                text_label.set_xalign(0.0 if index == 0 else 1.0)
                if index == 0:
                    text_label.set_hexpand(True)
                    text_label.set_halign(Gtk.Align.START)
                else:
                    text_label.set_size_request(widths[index], -1)
                inner.append(text_label)
            if on_click is not None:
                host.set_child(inner)
                return host
            return inner

        table.append(margins(row(["PORT", "RUNS", "AVG FPS", "1% LOW", "PLAYED", "LAST RUN"], header=True),
                             bottom=4))
        ordered = sorted(groups.items(),
                         key=lambda kv: -_session_weighted([r for r in kv[1] if r.has_frames],
                                                           lambda r: r.avg_fps))
        for port_id, runs in ordered:
            framed = [r for r in runs if r.has_frames]
            avg = _session_weighted(framed, lambda r: r.avg_fps)
            low = _session_weighted(framed, lambda r: r.low1_fps)
            last = _dt.datetime.fromtimestamp(max(r.started for r in runs))
            name = runs[0].port_name

            def pick(target=port_id) -> None:
                if target in self._session_ports:
                    self.session_filter.set_selected(self._session_ports.index(target))

            table.append(row([
                name, str(len(runs)), f"{avg:.1f}" if avg else "\u2014",
                f"{low:.1f}" if low else "\u2014",
                duration_text(sum(r.seconds for r in runs)), last.strftime("%d %b"),
            ], pick))

    def _apply_session_columns(self) -> None:
        """Three cards across where the window affords it, two below, one in the Deck layout."""
        if not hasattr(self, "session_list"):
            return
        if self.deck_layout:
            columns = 1
        else:
            width = self.get_width() or 1240
            columns = 3 if width >= 1160 else 2
        self.session_list.set_max_children_per_line(columns)

    def _watch_session_width(self) -> bool:
        if not hasattr(self, "session_list"):
            return True
        columns = 1 if self.deck_layout else (3 if self.get_width() >= 1160 else 2)
        if self.session_list.get_max_children_per_line() != columns:
            self.session_list.set_max_children_per_line(columns)
        return True

    def _session_filter_changed(self) -> None:
        if self._session_filter_busy:
            return
        self.refresh_sessions()

    def refresh_sessions(self) -> None:
        if not hasattr(self, "session_list"):
            return
        # A refresh always lands on the cards, as the Windows report does.
        self.session_stack.set_visible_child_name("list")
        reports = session_reports.list_reports()
        ports = sorted({(r.port_id, r.port_name) for r in reports}, key=lambda pair: pair[1].lower())
        selected = None
        try:
            index = self.session_filter.get_selected()
            if 0 <= index < len(self._session_ports):
                selected = self._session_ports[index]
        except Exception:  # noqa: BLE001
            selected = None

        if [port for port, _name in ports] != self._session_ports[1:]:
            self._session_filter_busy = True
            try:
                names = ["All ports"] + [name for _port, name in ports]
                self.session_filter.set_model(Gtk.StringList.new(names))
                self._session_ports = [None] + [port for port, _name in ports]
                keep = self._session_ports.index(selected) if selected in self._session_ports else 0
                self.session_filter.set_selected(keep)
            finally:
                self._session_filter_busy = False

        days = (0, 90, 30, 7)[self.session_range.get_selected()] \
            if 0 <= self.session_range.get_selected() < 4 else 0
        cutoff = time.time() - days * 86400 if days else None
        shown = [r for r in reports
                 if (selected is None or r.port_id == selected)
                 and (cutoff is None or r.started >= cutoff)]
        sort_index = self.session_sort.get_selected()
        sort_key = ("new", "avg", "low", "long")[sort_index] if 0 <= sort_index < 4 else "new"
        shown.sort(key={
            "avg": lambda r: r.avg_fps,
            "low": lambda r: r.low1_fps,
            "long": lambda r: r.seconds,
        }.get(sort_key, lambda r: r.started), reverse=True)

        # The figures the filters select, not a note about them.
        self.session_summary_card.set_visible(bool(shown))
        if shown:
            framed = [r for r in shown if r.has_frames]
            avg = _session_weighted(framed, lambda r: r.avg_fps)
            low = _session_weighted(framed, lambda r: r.low1_fps)
            ports_shown = len({r.port_id for r in shown})
            labels = self._session_summary_labels
            labels["runs"].set_text(str(len(shown)))
            labels["time"].set_text(duration_text(sum(r.seconds for r in shown)))
            labels["avg"].set_text(f"{avg:.1f} fps" if avg else "\u2014")
            labels["low"].set_text(f"{low:.1f} fps" if low else "\u2014")
            labels["ports"].set_text(str(ports_shown))

        self._render_session_ports(shown)
        _clear(self.session_list)
        self._session_card_focus = None
        filtered = selected is not None or days > 0
        if not reports:
            self.session_hint.set_text("Nothing kept yet. Play a port and its report lands here.")
        elif not shown:
            self.session_hint.set_text(f"{len(reports)} kept. Nothing matches these filters.")
        else:
            frames = sum(1 for r in shown if r.has_frames)
            self.session_hint.set_text(
                f"{len(shown)} {'session' if len(shown) == 1 else 'sessions'} \u00b7 "
                f"{duration_text(sum(r.seconds for r in shown))} played"
                + (f" \u00b7 {frames} with frame times" if frames < len(shown) else "")
                + (" \u00b7 the last 20 per port" if not filtered else "")
                + ". Open a card for the full report.")
        self._session_empty.set_visible(not reports)
        self._session_empty_port.set_visible(bool(reports) and not shown)
        for report in shown:
            self.session_list.append(self._session_card(report))

    def _session_card(self, report: session_reports.SessionReport) -> Gtk.Widget:
        card = Gtk.Button()
        card.add_css_class("sessioncard")
        card.set_hexpand(True)
        card.set_valign(Gtk.Align.START)
        content = box(True, 0)

        strip = box(False, 0, "sessionstrip")
        strip.set_size_request(-1, 3)
        content.append(strip)

        top = box(False, 8)
        name = label(report.port_name, "cardtitle", ellipsize=True, selectable=False)
        name.set_hexpand(True)
        name.set_halign(Gtk.Align.START)
        top.append(name)
        shots = getattr(report, "shots", None) or []
        if shots:
            chip = box(False, 0, "shotschip")
            chip.set_valign(Gtk.Align.CENTER)
            chip.append(label(f"{len(shots)} shot{'s' if len(shots) != 1 else ''}", selectable=False))
            top.append(chip)
        content.append(top)
        content.append(margins(label(f"{session_when(report.started)} · played {duration_text(report.seconds)}",
                                     "meta", selectable=False), top=2))
        content.append(margins(label("build " + (report.build or "unknown"), "meta", selectable=False), top=2))
        content.append(fps_block(report, compact=True))

        stats = Gtk.Grid(column_homogeneous=True, column_spacing=6)
        stats.set_margin_top(10)
        has = report.has_frames
        cells = (
            (f"{report.avg_fps:.1f} fps" if has else "—", "AVERAGE", False),
            (f"{report.median_fps:.1f} fps" if has else "—", "MEDIAN", True),
            (f"{report.low1_fps:.1f} fps" if has else "—", "1% LOW", False),
        )
        for index, (value, key, accent) in enumerate(cells):
            cell = box(True, 1)
            value_label = label(value, "sessionstat", ellipsize=True, selectable=False)
            if accent:
                value_label.add_css_class("accent")
            cell.append(value_label)
            cell.append(label(key, "colhead", selectable=False))
            stats.attach(cell, index, 0, 1, 1)
        content.append(stats)

        card.set_child(content)
        card.set_tooltip_text("Open the full report")

        def open_it(_button) -> None:
            self._session_card_focus = card
            self._open_session(report)

        card.connect("clicked", open_it)
        return card

    def _open_session(self, report: session_reports.SessionReport) -> None:
        back = build_session_view(self.session_detail, self, self.settings, report, self._back_to_sessions)
        self.session_stack.set_visible_child_name("detail")
        self.session_detail_scroll.get_vadjustment().set_value(0)
        if back is not None:
            back.grab_focus()

    def _back_to_sessions(self) -> None:
        self.session_stack.set_visible_child_name("list")
        card = self._session_card_focus
        if card is not None and card.get_parent() is not None:
            card.grab_focus()

    def _finish_session(self, code: int) -> None:
        if getattr(self, "_auto_minimised", False):
            self._auto_minimised = False
            self.unminimize()
            self.present()
        recorder = getattr(self, "_session", None)
        self._session = None
        if recorder is None:
            return
        try:
            report = recorder.finish(code)
        except Exception as ex:  # noqa: BLE001 - a report must never end the launch
            debug_log.write("sessions", f"finish failed: {ex}")
            return
        if report is None:
            return
        if getattr(self.settings, "session_reports", True):
            if self.stack.get_visible_child_name() == "sessions":
                self.refresh_sessions()
            if report.has_frames:
                self.set_status(f"Session kept: {report.avg_fps:.1f} fps · {duration_text(report.seconds)}")

    def _build_settings_page(self) -> Gtk.Widget:
        host = box(True, 0)
        try:
            win = SettingsWindow(self, self.settings, self.rig, self.scan,
                                 self._apply_game_folder, self._apply_ports_folder, self.protons,
                                 embedded=True)
            win.set_modal(False)
            win.theme_changed = lambda name: (theme.install_name(name),
                                              self._apply_decorations(),
                                              self.build_detail() if self.effort is not None else None)

            def protons_changed(found):
                self.protons = found
                self._update_runtime_badge()

            win.protons_changed = protons_changed
            win.check_now = lambda finished: self.load_ports(True, True, finished)
            win.ports_changed = lambda: self.load_ports(True, False)
            win.changed = self._settings_changed
            win.deck_changed = self._apply_deck_layout
            win.mcp_changed = self._apply_mcp
            win.mcp_running = lambda: bool(self._mcp_server and self._mcp_server.running)
            win.refresh_mcp_status()
            outer = win.get_child()
            if outer is not None:
                win.set_child(None)
                outer.unparent()
                footer = outer.get_last_child()
                if footer is not None:
                    footer.set_visible(False)
                host.append(outer)
                outer.set_vexpand(True)
            self.settings_window = win
        except Exception as ex:  # noqa: BLE001
            host.append(label("Settings could not open: " + str(ex), "meta"))
            debug_log.write("error", "settings page: " + repr(ex))
        return host

    def _settings_changed(self) -> None:
        self._apply_motion()
        self._apply_decorations()
        if getattr(self.settings, "gpu_adapter", None):
            try:
                self.rig = system_info.detect(self.settings.gpu_adapter)
            except Exception:  # noqa: BLE001
                pass
        self._apply_check_timer()
        self._update_check_text()
        if self.effort is not None and not self.busy:
            self.build_detail()
        for r in self.rows:
            r.refresh()

    def _maybe_check_setup(self) -> bool:
        """Once per install: prove the folders and the tools before the first install has to."""
        # The smoke test is not a first run: a modal report there has nobody to dismiss it.
        if os.environ.get("VICELAUNCHER_SMOKE_SECONDS"):
            return False
        marker = os.path.join(paths.local_root(), "setup-checked")
        if os.path.exists(marker):
            return False
        try:
            os.makedirs(os.path.dirname(marker), exist_ok=True)
            open(marker, "w", encoding="utf-8").close()
        except OSError:
            pass
        self._check_setup("Checked just now, on first start.")
        return False

    def _check_setup(self, subtitle: str = "Checked just now, using the folders in Settings.") -> None:
        from ..services import setup_check

        def work():
            items = setup_check.run(self.settings)
            # One-click installs for the root-only tools, as a polkit prompt. A shell chain (an
            # immutable image) is left as the printed command, because it needs a reboot anyway.
            fixes = []
            missing = {name for ok, name, _detail in items if not ok}
            for name, label in (("git", "Install git"), ("MinGW cross-linker", "Install MinGW")):
                if name not in missing:
                    continue
                tool = "git" if name == "git" else "mingw"
                argv = toolchain.pkexec_argv(toolchain.install_command(tool))
                if argv:
                    fixes.append((label, argv))
            return items, fixes

        def done(result):
            items, argv_fixes = result
            title, body = setup_check.describe(items)
            fixes: List[Tuple[str, Callable[[], None]]] = [
                (label, lambda a=argv: subprocess.Popen(a)) for label, argv in argv_fixes]
            ErrorReportWindow(self, "Setup check", body, subtitle, offer_issue=False, external_url=None,
                              header=title, settings=self.settings, fixes=fixes).present()

        background(work, done, lambda ex: debug_log.write("error", f"setup check: {ex}"))

    def _is_current(self, effort: Optional[Effort]) -> bool:
        """The selected port is this one. Compared by id: a tracker refresh rebuilds the Effort objects."""
        return effort is not None and self.effort is not None and self.effort.id == effort.id

    def _row_for(self, effort: Effort) -> Optional[PortRow]:
        return next((r for r in self.rows if r.effort.id == effort.id), None)

    def set_status(self, text: str) -> None:
        self.status_text.set_text(text)
        self.status_text.set_tooltip_text(text or None)

    # ================================================================================== startup

    def _loaded(self):
        def detect():
            # One source failing must not blank the other: a Proton scan that raises used to take
            # the CPU and GPU with it, leaving "Unknown GPU / Unknown CPU" on the settings page (#188).
            try:
                protons = proton.discover_protons()
            except Exception:  # noqa: BLE001 - the rig is still worth having
                protons = []
            return system_info.detect(), protons

        def done(result):
            self.rig, self.protons = result
            debug_log.write("system", f"{self.rig.gpu_name} · {self.rig.vram_gb} GB VRAM · {self.rig.cpu} · "
                                      f"{self.rig.ram_gb} GB RAM · {self.rig.os}")
            for line in proton.describe(self.protons) or ["no Proton found"]:
                debug_log.write("proton", line)
            self._apply_check_timer()
            self.tracker_text.set_text("")
            if self._maybe_portwatch_migration():
                return
            self.load_ports(self.settings.check_on_start, True, self._scan_game_folder)

        def failed(ex):
            debug_log.write("system", f"detection failed: {ex}")
            try:
                rig = system_info.detect()
            except Exception:  # noqa: BLE001
                rig = Rig()
            done((rig, []))

        background(runners.refresh)
        background(detect, done, failed)
        return False

    def _maybe_portwatch_migration(self) -> bool:
        """First start after the PortWatch-only update: ask once for existing installs."""
        if legacy_ports.hide_old_once(self.settings):
            port_store.save_settings(self.settings)
        if not self.settings.portwatch_migration_done:
            if not legacy_ports.needs_prompt(self.settings):
                legacy_ports.mark_fresh(self.settings)
                return False
        else:
            return False

        def chosen(keep_all: Optional[bool]) -> None:
            if keep_all is not None:
                try:
                    legacy_ports.apply_choice(self.settings, keep_all)
                except Exception as ex:  # noqa: BLE001 - the dialog must still continue to PortWatch
                    debug_log.write("portwatch", f"migration snapshot failed: {ex}")
                    self.settings.portwatch_migration_done = True
                    port_store.save_settings(self.settings)
            self.load_ports(True, False, self._scan_game_folder)

        self._migration_window = PortWatchMigrationWindow(self, chosen)
        self._migration_window.present_prompt()
        return True

    def _scan_game_folder(self) -> None:
        # After the list, not before: the summary is cosmetic and the game tree can take seconds.
        folder = self.settings.game_folder
        if not folder:
            return

        def done(scan):
            self.scan = scan
            if not self.busy and not self.running:
                self.build_detail()
        background(lambda: system_info.scan(folder), done)

    def _apply_check_timer(self) -> None:
        if self._check_timer:
            GLib.source_remove(self._check_timer)
            self._check_timer = 0
        if self.settings.check_interval_minutes <= 0:
            return
        minutes = max(5, self.settings.check_interval_minutes)

        def tick():
            self.load_ports(True, True)
            return True
        self._check_timer = GLib.timeout_add_seconds(minutes * 60, tick)

    # ================================================================================== tracker

    def _compat_hidden(self, row) -> bool:
        e = row.effort
        return (not self.show_incompatible and not row.installed
                and not port_store.port_exists(self.settings, e.id) and self._wrong_vendor(e))

    def load_ports(self, force: bool, notify: bool, on_done: Optional[Callable[[], None]] = None) -> None:
        self._ports_gen = getattr(self, "_ports_gen", 0) + 1
        gen = self._ports_gen
        if self.effort is None and not self.rows:
            self.list_note = "Checking PortWatch\u2026" if force else "Loading ports\u2026"
            self.build_detail()
        self._show_check(True, "Checking PortWatch\u2026" if force else "Loading\u2026")
        task = activity.start("Refreshing ports" if force else "Loading ports",
                              "Reading PortWatch's port list\u2026" if force else "Reading the port list\u2026")
        self._ports_task = task

        def current() -> bool:
            return gen == getattr(self, "_ports_gen", 0)

        def finish():
            if not current():
                return
            if self._ports_task is not None:
                activity.complete(self._ports_task, "Port list loaded")
                self._ports_task = None
            self._show_check(False, None)
            if on_done is not None:
                on_done()

        def work():
            activity.update(task, "Reading PortWatch\u2026")
            return portwatch.load(force)

        def done(result):
            if not current():
                activity.cancel(task, "Superseded")
                return
            try:
                self._apply_tracker(result, notify, finish)
            except Exception as ex:  # noqa: BLE001
                if not current():
                    activity.cancel(task, "Superseded")
                    return
                if self._ports_task is not None:
                    activity.fail(self._ports_task, str(ex))
                    self._ports_task = None
                self._tracker_error = str(ex)
                self.set_status("PortWatch failed: " + str(ex))
                self.list_note = "Nothing to list \u2014 PortWatch could not be read. Press Refresh."
                if self.effort is None:
                    self.build_detail()
                finish()

        def failed(ex):
            if not current():
                activity.cancel(task, "Superseded")
                return
            if self._ports_task is not None:
                activity.fail(self._ports_task, str(ex))
                self._ports_task = None
            self._tracker_error = str(ex)
            self.set_status("PortWatch failed: " + str(ex))
            self.list_note = "Nothing to list \u2014 PortWatch could not be read. Press Refresh."
            if self.effort is None:
                self.build_detail()
            finish()

        background(work, done, failed)

    def _apply_tracker(self, result, notify: bool, finish: Callable[[], None]) -> None:
        ordered = list(getattr(result, "efforts", None) or [])
        # Every old Build Watch port stays listed; PortWatch rows already in ordered take priority
        # by id or repository. Then the old migration snapshot, then runners/users.
        legacy_ports.merge_into(ordered, legacy_ports.buildwatch_snapshot())
        legacy_ports.merge_into(ordered, list(legacy_ports.load(self.settings)))
        # Every shipped or user runner stays a first-class port row, merged by id/repo.
        runners.merge_into(ordered)

        # Build Watch does not publish star counts, so they come from GitHub, cached for a day.
        stars.apply_cached(ordered)

        for e in ordered:
            if not e.from_portwatch and not e.retired and not runners.is_user_entry(e.id):
                e.mark_buildwatch_only()
            try:
                recipe = recipe_store.load(e.id)
                e.vram = int(recipe.vram or 0)
                if getattr(recipe, "linux_badge", False):
                    e.linux_badge = True
                    if getattr(recipe, "linux_fit", 0):
                        e.linux_fit = int(recipe.linux_fit)
            except Exception:  # noqa: BLE001 - a missing or broken recipe just leaves the fit alone
                e.vram = 0
            e.fit = score.fit(e, self.rig)

        ordered = legacy_ports.filter_outdated_buildwatch(self.settings, ordered)

        # A native Linux build is the best fit that platform can get: no Proton, no translation.
        # On Windows it is listed so it can be seen, but it has nothing to run. The floor only
        # applies to a build that has measurements and is not made for the other GPU vendor.
        if not sys.platform.startswith("win"):
            for e in ordered:
                floor = score.native_linux_fit(e, self.rig)
                if floor is not None:
                    e.fit = max(e.fit, floor)

        # A link the user chose applies to every row, not only the one on screen.
        for e in ordered:
            chosen = self.settings.repo_overrides.get(e.id)
            if chosen:
                e.repo = chosen

        # Is each repository still there? Only for builds that clone GitHub: a port with a mirror
        # (homepage or clone), a hosted file or a manual build is not judged by its dead link.
        checkable = []
        for e in ordered:
            try:
                r = recipe_store.load(e.id)
            except Exception:  # noqa: BLE001
                continue
            if r.homepage or r.clone or (r.source.type or "") in ("url",):
                continue
            checkable.append(e)
        for e in ordered:
            try:
                r = recipe_store.load(e.id)
                if r.homepage or r.clone or (r.source.type or "") == "url":
                    e.repo_gone = False
            except Exception:  # noqa: BLE001
                pass
        background(lambda: repo_check.check_all(checkable), self._apply_repo_checks)

        ordered.sort(key=lambda e: (-e.fit, -e.percent))
        # The gold outline marks the furthest-along port that runs on this PC, and only one
        # with a repository: a hosted build with no link cannot be installed or looked at.
        best = score.furthest_along(ordered, self.rig, sys.platform.startswith("win"))
        for i, e in enumerate(ordered):
            e.rank = i + 1

        self._tracker_error = str(getattr(result, "error", None) or "") if not ordered else ""
        selected_id = self.effort.id if self.effort is not None else self.settings.selected_port
        self.restoring = True
        for r in self.rows:
            self.port_list.remove(r.row)
        self.rows = []
        self.row_of = {}
        for e in ordered:
            r = PortRow(e, port_store.load_state(self.settings, e.id), e is best)
            # A reload during an install must not drop the bar that is still moving.
            p = self.install_progress
            if p is not None and p.phase not in ("Ready", "Failed", "Cancelled") and self.installing_id == e.id:
                r.set_install_progress(True, (p.percent or 0) / 100.0, p.detail)
            self.rows.append(r)
            self.row_of[r.row] = r
            self.port_list.append(r.row)
        self.restoring = False
        self._apply_sort()
        self._load_port_sizes()
        self.port_count.set_text(count_text(len(ordered), "port"))
        background(lambda: stars.fetch(ordered), self._apply_star_counts)

        now = getattr(result, "fetched_at", None) or utc_now()
        offline = bool(getattr(result, "offline", False))
        error = getattr(result, "error", None)
        built_in = bool(getattr(result, "built_in", False))
        self.list_note = None if ordered else "Nothing to list \u2014 PortWatch could not be read. Press Refresh."
        self._tracker_error = str(error) if (error and not ordered) else ""
        debug_log.write("portwatch", f"{'offline' if offline else 'online'} \u00b7 {len(ordered)} listed"
                                    + (f" \u00b7 {error}" if error else ""))
        self.settings.last_check_utc = utc_iso(now)
        fresh = self._detect_new_ports(ordered)
        port_store.save_settings(self.settings)
        if offline:
            self.tracker_text.set_text("offline \u00b7 built-in list" if built_in else f"offline \u00b7 last data {ago(now)}")
        else:
            self.tracker_text.set_text(f"checked {ago(now)}")
        if error and not ordered:
            self.set_status(f"Could not read PortWatch: {error}")
        elif offline:
            self.set_status(f"{count_text(len(ordered), 'PortWatch port')} \u00b7 offline"
                            + (f" ({error})" if error else "")
                            + f" \u00b7 best for your rig: {ordered[0].name if ordered else 'none'}")
        else:
            self.set_status(
                f"{count_text(len(ordered), 'PortWatch port')} \u00b7 best for your rig: "
                f"{ordered[0].name if ordered else 'none'}")

        pick = next((r for r in self.rows if r.effort.id == selected_id), self.rows[0] if self.rows else None)
        if pick is not None:
            self.restoring = True
            self.port_list.select_row(pick.row)
            self.restoring = False
            if self.effort is not pick.effort:
                self._select(pick)
        else:
            self.effort = None
            self.build_detail()

        self._load_board_numbers()
        if self._ports_task is not None:
            activity.complete(self._ports_task, f"{count_text(len(ordered), 'port')} listed")
            self._ports_task = None

        def after_ports():
            def after_app():
                if notify:
                    self._notify_new_ports(fresh)
                finish()
            self._check_app_update(after_app)
        self.check_port_updates(after_ports)

    def _apply_star_counts(self, updates: Optional[dict]) -> None:
        if not updates:
            return
        for row in self.rows:
            api = stars.lookup_repo(row.effort.repo)
            count = int((updates or {}).get(api) or 0)
            if count and row.effort.stars != count:
                row.effort.stars = count
                row.refresh()

    def _apply_repo_checks(self, gone_ids) -> None:
        if not gone_ids:
            return
        gone = set(gone_ids)
        for row in self.rows:
            if row.effort.id not in gone:
                continue
            try:
                r = recipe_store.load(row.effort.id)
                if r.homepage or r.clone or (r.source.type or "") == "url":
                    continue
            except Exception:  # noqa: BLE001
                continue
            row.effort.repo_gone = True
            row.refresh()
        if self.effort is not None and self.effort.id in gone:
            self.build_detail()

    def _load_board_numbers(self) -> None:
        """How many reviews each port has, and whether it moved since yesterday."""
        background(lambda: board.snapshot(self.settings), self._apply_board_numbers)

    def _apply_board_numbers(self, data: Optional[dict]) -> None:
        if not data or not self.rows:
            return
        by_id = {p.get("id"): p for p in (data.get("ports") or []) if p.get("id")}
        for r in self.rows:
            row = by_id.get(r.effort.id)
            if row is not None:
                r.effort.board_reviews = int(row.get("reviews") or 0)
                r.effort.board_verdict = float(row.get("verdict") or 0)

        # A day the board could not be read is not written down: the arrow keeps comparing with the
        # last day that was.
        daily_trend.apply([r.effort for r in self.rows])
        for r in self.rows:
            r.refresh()
        self._apply_sort()

    def _sort_clicked(self, key: str) -> None:
        if self.sort_key == key:
            self.sort_desc = not self.sort_desc
        else:
            self.sort_key, self.sort_desc = key, True
        self._apply_sort()
        debug_log.write("app", f"sorted ports by {self.sort_key} {'desc' if self.sort_desc else 'asc'}")

    def _sort_selected(self, dropdown, _param) -> None:
        if self._sort_filling:
            return
        index = dropdown.get_selected()
        if 0 <= index < len(self.sort_keys):
            key = self.sort_keys[index]
            if key != self.sort_key:
                self.sort_key, self.sort_desc = key, True
                self._apply_sort()
                debug_log.write("app", f"sorted ports by {self.sort_key} desc")

    def _sort_dir_clicked(self) -> None:
        self.sort_desc = not self.sort_desc
        self._apply_sort()
        debug_log.write("app", f"sorted ports by {self.sort_key} {'desc' if self.sort_desc else 'asc'}")

    def _sort_head_clicked(self, key: str) -> None:
        if key == self.sort_key:
            self.sort_desc = not self.sort_desc
        else:
            self.sort_key, self.sort_desc = key, True
        self._apply_sort()
        debug_log.write("app", f"sorted ports by {self.sort_key} {'desc' if self.sort_desc else 'asc'}")

    def _show_incompat_changed(self, on: bool) -> None:
        self.show_incompatible = bool(on)
        self._apply_filter()

    def _apply_sort(self) -> None:
        key = {"speed": lambda r: r.effort.fps, "graphics": lambda r: r.effort.render,
               "progress": lambda r: r.effort.percent,
               "reviews": lambda r: (r.effort.board_verdict, r.effort.board_reviews)}.get(self.sort_key, lambda r: r.effort.fit)
        # A stable sort keeps the tracker order for ties, like List.Sort on the previous order.
        items = sorted(self.rows, key=key, reverse=self.sort_desc)
        for i, r in enumerate(items):
            r.order = i
            r.set_rank(i + 1)
        self.rows = items
        self.port_list.invalidate_sort()
        self._update_sort_heads()
        self._apply_filter()

    def _filter_changed(self, index: int) -> None:
        keys = ("all", "installed", "update", "custom")
        self.filter_key = keys[index] if 0 <= index < len(keys) else "all"
        self._apply_filter()

    def _apply_filter(self) -> None:
        """Hides rows that do not match the search box and the chosen chip; keeps the order."""
        text = (self.search_box.get_text() or "").strip().lower() if self.search_box is not None else ""
        shown = 0
        for r in self.rows:
            e = r.effort
            hit = (not text
                   or text in (e.name or "").lower()
                   or text in (e.repo or "").lower()
                   or text in (e.id or "").lower())
            if hit and self._compat_hidden(r):
                hit = False
            if hit:
                hit = {"installed": r.installed, "update": r.needs_update,
                       "custom": runners.is_user_entry(e.id)}.get(self.filter_key, True)
            r.row.set_visible(hit)
            if hit:
                shown += 1
        if self.filter_note is not None:
            self.filter_note.set_text("" if shown == len(self.rows) else f"{shown} of {len(self.rows)}")
        # A hidden selected row must not keep driving the detail pane's actions.
        if self.row is not None and not self.row.row.get_visible():
            replacement = next((r for r in self.rows if r.row.get_visible()), None)
            if replacement is not None:
                self.port_list.select_row(replacement.row)
            else:
                self.port_list.unselect_all()
                self.row = None
                self.effort = None
                self.recipe = None
                self.build_detail()
        self._refresh_play()

    def _update_sort_heads(self) -> None:
        if hasattr(self, "sort_drop"):
            self._sort_filling = True
            if self.sort_key in self.sort_keys:
                self.sort_drop.set_selected(self.sort_keys.index(self.sort_key))
            self._sort_filling = False
        if hasattr(self, "sort_dir_button"):
            self.sort_dir_button.set_label("\u25be" if self.sort_desc else "\u25b4")
        if hasattr(self, "sort_buttons"):
            arrow = " \u25be" if self.sort_desc else " \u25b4"
            titles = {"fit": "FIT", "speed": "SPEED", "graphics": "GRAPHICS",
                      "progress": "PROGRESS", "reviews": "REVIEWS"}
            for key, btn in self.sort_buttons.items():
                btn.set_label(titles.get(key, key.upper()) + (arrow if key == self.sort_key else ""))

    def _load_port_sizes(self) -> None:
        for r in list(self.rows):
            pid = r.effort.id
            if not port_store.port_exists(self.settings, pid):
                r.set_size(-1)
                continue
            if pid in self.port_sizes:
                r.set_size(self.port_sizes[pid])
                continue
            d = paths.port_dir(self.settings, pid)

            def work(d=d):
                # The game folder is links, not extra space: count only the port's own files.
                return sum(fs_util.dir_size(os.path.join(d, sub)) for sub in ("app", "archive", "logs", "runtime",
                                                                               "compatdata"))

            def done(n, pid=pid, r=r):
                self.port_sizes[pid] = n
                r.set_size(n)
            background(work, done)

    def _detect_new_ports(self, ordered: List[Effort]) -> List[Effort]:
        ids = [e.id for e in ordered]
        known = self.settings.known_ports
        if not known:
            self.settings.known_ports = ids
            return []
        fresh = [e for e in ordered if e.id not in known]
        for i in ids:
            if i not in known:
                known.append(i)
        return fresh

    def _notify_new_ports(self, fresh: List[Effort]) -> None:
        if not self.settings.notify_new_ports:
            return
        interesting = sorted((e for e in fresh if e.fit >= 70), key=lambda e: -e.fit)[:3]
        if not interesting:
            return
        title = "New GTA VI port" if len(interesting) == 1 else f"{len(interesting)} new GTA VI ports"
        body = "\n".join(f"{e.name} — fit {e.fit}/100, {fmt0(e.fps)} fps ({e.gpu_text})" for e in interesting)
        try:
            self.notifier = self.notifier or Notifier()
            self.notifier.notify(title, body)
        except Exception:  # noqa: BLE001
            pass

    # ---------------------------------------------------------------------------------- app-wide tasks

    def _activity_changed(self) -> None:
        if self._activity_pending:
            return
        self._activity_pending = True
        GLib.idle_add(self._render_activity)

    def _activity_tick(self) -> bool:
        self._render_activity()
        if not self.activity_panel.get_visible():
            self._activity_timer = 0
            return False
        return True

    def _toggle_activity(self) -> None:
        self._activity_expanded = not self._activity_expanded
        self._render_activity()

    def _render_activity(self) -> bool:
        self._activity_pending = False
        if not hasattr(self, "activity_panel"):
            return False
        items = activity.snapshot()
        if not items:
            self.activity_panel.set_visible(False)
            self.activity_scroll.set_visible(False)
            self._activity_expanded = False
            for row in self._activity_ui.values():
                self.activity_rows_host.remove(row["root"])
            self._activity_ui.clear()
            self.activity_overall.set_indeterminate(False)
            self.activity_overall.widget.set_visible(False)
            self.activity_head.set_visible(False)
            return False

        self.activity_panel.set_visible(True)
        self.activity_head.set_visible(True)
        self.activity_toggle.set_label("Collapse" if self._activity_expanded else "Expand")
        self.activity_scroll.set_visible(self._activity_expanded)
        keep_ids = {task.id for task in items}
        for tid in list(self._activity_ui):
            if tid not in keep_ids:
                row = self._activity_ui.pop(tid)
                self.activity_rows_host.remove(row["root"])
        for task in items:
            row = self._activity_ui.get(task.id)
            if row is None:
                row_box = box(True, 0, "activityrow")
                head = box(False, 8)
                title = label("", "activitytitle", ellipsize=True)
                title.set_hexpand(True)
                pct = label("", "mono", "muted", "small", xalign=1)
                head.append(title)
                head.append(pct)
                row_box.append(head)
                detail = label("", "meta", "small", ellipsize=True)
                row_box.append(margins(detail, top=1, bottom=3))
                self.activity_rows_host.append(row_box)
                row = {"root": row_box, "title": title, "detail": detail, "percent": pct}
                self._activity_ui[task.id] = row
            row["title"].set_text(task.title)
            row["detail"].set_text(task.detail)
            if task.state == activity.RUNNING:
                row["percent"].set_text("Working…" if task.percent is None else f"{task.percent:.0f}%")
            elif task.state == activity.DONE:
                row["percent"].set_text("Done")
            else:
                row["percent"].set_text("Cancelled" if task.state == activity.CANCELLED else "Failed")

        active = [task for task in items if task.state == activity.RUNNING]
        if active:
            self.activity_overall.widget.set_visible(True)
            if len(active) == 1:
                only = active[0]
                self.activity_summary.set_text(activity.summary(1, only.title))
                self.activity_percent.set_text(activity.progress(only))
                if only.percent is None:
                    self.activity_overall.set_indeterminate(True)
                else:
                    self.activity_overall.set_indeterminate(False)
                    self.activity_overall.set_value(only.percent)
            else:
                self.activity_summary.set_text(activity.summary(len(active)))
                if any(task.percent is None for task in active):
                    self.activity_percent.set_text("Working…")
                    self.activity_overall.set_indeterminate(True)
                else:
                    avg = sum(task.percent or 0 for task in active) / len(active)
                    self.activity_percent.set_text(f"{avg:.0f}%")
                    self.activity_overall.set_indeterminate(False)
                    self.activity_overall.set_value(avg)
        else:
            last = items[-1]
            prefix = ("Done: " if last.state == activity.DONE else
                      "Cancelled: " if last.state == activity.CANCELLED else "Failed: ")
            self.activity_summary.set_text((prefix + last.title).upper())
            self.activity_percent.set_text("")
            self.activity_overall.set_indeterminate(False)
            self.activity_overall.widget.set_visible(False)

        if not self._activity_timer:
            self._activity_timer = GLib.timeout_add(500, self._activity_tick)
        return False

    def _show_check(self, checking: bool, text: Optional[str]) -> None:
        if checking:
            self.check_bar.set_visible(True)
            self.check_bar.set_indeterminate(True)
            self.check_text.set_text(text or "Checking…")
            self.check_text.remove_css_class("muted")
            if self._ports_task is not None:
                activity.update(self._ports_task, text or "Checking…")
        else:
            self.check_bar.set_visible(False)
            self._update_check_text()

    def _update_check_text(self) -> None:
        if self.check_bar.widget.get_visible():
            return
        last = parse_utc(self.settings.last_check_utc)
        self.check_text.set_text("not checked yet" if last is None else "checked " + ago(last))
        self.check_text.add_css_class("muted")

    def _refresh_clicked(self) -> None:
        self.refresh_button.set_sensitive(False)
        self.settings_button.set_sensitive(False)

        def done():
            self.refresh_button.set_sensitive(True)
            self.settings_button.set_sensitive(True)
        self.load_ports(True, True, done)

    # ================================================================================== selection

    def _row_selected(self, _lb, row) -> None:
        if row is None or row not in self.row_of:
            return
        port = self.row_of[row]
        if self.restoring:
            return
        self._select(port)

    def _row_activated(self, _lb, row) -> None:
        """A on a port opens its card at the main action; B goes back to the list."""
        port = self.row_of.get(row)
        if port is None:
            return
        self.port_list.select_row(row)
        if self.effort is not port.effort:
            self._select(port)
        self._focus_detail()

    def _focus_detail(self) -> None:
        """Put the ring on Launch (or the first action) and show the top of the card."""
        adjustment = self.detail_scroll.get_vadjustment()
        if adjustment is not None:
            adjustment.set_value(adjustment.get_lower())
        button = getattr(getattr(self, "primary", None), "button", None)
        if button is not None and button.get_visible() and button.get_sensitive():
            button.grab_focus()
            return
        if getattr(self, "detail", None) is not None:
            self.detail.child_focus(Gtk.DirectionType.TAB_FORWARD)

    def pad_back(self) -> bool:
        """B on the main window: the open card steps back to the port list, never quits."""
        if self.stack.get_visible_child_name() == "ports":
            row = self.port_list.get_selected_row()
            if row is not None:
                row.grab_focus()
        return True

    def _select(self, port: PortRow) -> None:
        try:
            if self.prep is not None and not self.prep.finished:
                # A warm-up belongs to the port whose card is open.
                self.prep.stop()
                self.prep = None
            self.row = port
            self.effort = port.effort
            if not self.restoring:
                self.settings.selected_port = self.effort.id
                port_store.save_settings(self.settings)
            self.state = port_store.load_state(self.settings, self.effort.id)
            self.recipe = recipe_store.load(self.effort.id)
            debug_log.write("app", f"selected {self.effort.id} · phase={self.state.phase} ready={self.state.is_ready} "
                                   f"canLaunch={self.state.can_launch}")
            if not self.recipe.repo.strip():
                self.recipe.repo = self.effort.repo
            override = self.settings.repo_overrides.get(self.effort.id)
            if override:
                self.recipe.repo = override
                if not self.recipe.homepage:
                    self.recipe.homepage = override
                self.effort.repo = override
            self._refresh_state_paths(self.effort, self.recipe, self.state)
            self._load_flags()
            self.build_detail()
        except Exception as ex:  # noqa: BLE001
            self.set_status(f"Could not open {port.name}: {ex}")

    def _refresh_state_paths(self, effort: Effort, recipe: Recipe, state: PortState) -> None:
        """A workspace move leaves stored absolute paths stale; the recipe decides where a port lives."""
        exe = install_engine.resolve_path(self.settings, effort.id, recipe.run.exe)
        if not exe or not os.path.isfile(exe):
            return
        work = install_engine.resolve_path(self.settings, effort.id, recipe.run.working_dir) or state.work_dir
        changed = state.exe != exe or state.work_dir != work
        state.exe, state.work_dir = exe, work
        if changed:
            port_store.save_state(self.settings, effort.id, state)

    def _load_flags(self) -> None:
        if self.effort is None or self.recipe is None:
            return
        cached = port_store.load_flag_cache(self.settings, self.effort.id)
        # Cached/user edits come first so an entry added to flags.json (incl. an existing key) is kept.
        self.flags = flag_scanner.merge(cached, self.recipe.flags)
        self.options = port_store.load_options(self.settings, self.effort.id)
        for f in self.flags:
            on = (self.options[f.key] == "1" if f.key in self.options
                  else f.default == "1" or (f.kind == "Env" and bool((f.default or "").strip())))
            value = self.options.get(f.key + ":value")
            if value is None:
                value = f.default
                if not (value or "").strip() and (f.value or "").strip():
                    value = f.value
            f.is_checked = on
            f.value = None if f.kind == "Switch" else value
        # An install from an older build may predate the scanner: fill the gap once.
        if self.state.is_ready and not port_store.flag_cache_exists(self.settings, self.effort.id):
            self._rescan_flags()

    # ================================================================================== detail

    def build_detail(self) -> None:
        _clear(self.detail)
        self.bar = self.phase_text = self.primary = self.cancel_button = self.uninstall_button = None
        self.log_view = self.log_scroll = self.log_toggle = self.copy_log_button = None
        self.options_host = self.runtime_badge = None
        self.prep_button = self.tools_button = None
        self.live_label = None
        self._version_dropdown = None

        if self.effort is None:
            self.detail.append(label(self.list_note or "Choose a port above.", "muted", wrap=True))
            return
        if self.recipe is None:
            self.detail.append(label("No install recipe for this port in this build.", "muted", wrap=True))
            return
        e = self.effort
        self.detail.append(self._build_header(e))
        if e.from_buildwatch and not e.from_portwatch and not runners.is_user_entry(e.id):
            self.detail.append(self._build_buildwatch_notice())
        if (self.recipe.notice.title or "").strip():
            card = self._build_recipe_notice()
            if card is not None:
                self.detail.append(card)
        if looks_private(e.name):
            self.detail.append(self._build_private_notice(e))
        elif e.repo_gone:
            self.detail.append(self._build_nuked_notice(e))
        if e.platform == "linux" and sys.platform.startswith("win"):
            self.detail.append(margins(label(
                "NATIVE LINUX — this build runs on Linux only. It is listed here so you can see it, "
                "but it cannot be installed or launched from Windows.", "meta", wrap=True), bottom=10))

        # Who is in this port right now, from the public board. Read in the background so the
        # card never waits on the network.
        self.live_label = label("reading the board…", "meta")
        self.detail.append(margins(self.live_label, top=4, bottom=10))
        threading.Thread(target=self._load_live, args=(e.id,), daemon=True).start()
        if not looks_private(e.name) and not recipe_store.has_recipe(e.id):
            card = self._build_unsupported()
            if card is not None:
                self.detail.append(card)
        self.detail.append(self._build_actions())
        self.detail.append(self._build_progress())
        self.detail.append(self._build_band(e))
        if self.row is not None and self.row.needs_update and not self._pinned_tag():
            self.detail.append(self._build_update_box())
        self.detail.append(self._build_body(e))
        self.detail.append(margins(divider(), top=20, bottom=20))
        self._build_options()
        if self.recipe.notes.strip():
            notes = margins(label(self.recipe.notes, "meta", wrap=True, max_chars=110), top=10)
            notes.set_halign(Gtk.Align.START)
            self.detail.append(notes)
        self.detail.append(self._build_log())
        self._update_actions()
        self._update_progress(None)
        self._refresh_log_box()
        GLib.idle_add(lambda: (self.detail_scroll.get_vadjustment().set_value(0), False)[1])

    def _apply_deck_layout(self, enabled: Optional[bool] = None) -> None:
        """The Deck layout: larger text and targets, one column, and maximised in Gaming Mode."""
        if enabled is not None:
            self.deck_layout = enabled
        theme.set_deck(self.deck_layout)
        if self.deck_layout:
            self.add_css_class("deck")
            fit_to_screen(self, 1180, 720)
            if steam_deck.in_gaming_mode():
                self.maximize()
        else:
            self.remove_css_class("deck")
            if self.is_maximized():
                self.unmaximize()
        if self.effort is not None and self.get_child() is not None and not self.busy:
            self.build_detail()
        self._apply_session_columns()

    def _watch_detail_width(self) -> bool:
        """One column below ~980px (1280 in the Deck layout): the side card goes under the text."""
        width = self.detail.get_width()
        if width <= 0:
            return True
        narrow = width < (1280 if self.deck_layout else 980)
        if self._narrow_body is None or narrow != self._narrow_body:
            self._narrow_body = narrow
            if self.effort is not None and not self.busy:
                self.build_detail()
        self._watch_session_width()
        return True

    def _progress_place(self, e: Effort) -> int:
        """1..3 for the furthest-along supported ports on this PC that have a repository, else 0."""
        windows = sys.platform.startswith("win")
        if (not (e.repo or "").strip() or (e.percent or 0) <= 0
                or (e.from_buildwatch and not e.from_portwatch)
                or not score.supported_here(e, self.rig, windows)):
            return 0
        ranked = sorted((r.effort for r in self.rows
                         if (r.effort.repo or "").strip() and (r.effort.percent or 0) > 0
                         and not (r.effort.from_buildwatch and not r.effort.from_portwatch)
                         and score.supported_here(r.effort, self.rig, windows)),
                        key=lambda item: -(item.percent or 0))[:3]
        for index, item in enumerate(ranked, start=1):
            if item.id == e.id:
                return index
        return 0

    def _build_header(self, e: Effort) -> Gtk.Widget:
        stack = margins(box(True, 0), bottom=10)
        row = box(False, 0)
        name = label(e.name, "h1", wrap=True)
        name.set_hexpand(True)
        row.append(name)
        place = self._progress_place(e)
        if place:
            rank_gold = GoldRank(f"#{place}", place)
            rank_gold.set_margin_start(10)
            rank_gold.set_tooltip_text(
                "The furthest-along port that runs on this PC, with a repository" if place == 1
                else f"Number {place} of the furthest-along ports that run on this PC, with a repository")
            row.append(rank_gold)
        rank = label(self.row.rank if self.row else f"{e.rank:02d}", "mono", "muted")
        rank.set_valign(Gtk.Align.END)
        row.append(rank)
        stack.append(row)
        meta = [e.gpu_text]
        if e.approach.strip():
            meta.append(e.approach)
        if e.stars:
            meta.append(f"{e.stars} ★")
        meta.append(e.repo)
        stack.append(margins(label("   ·   ".join(meta), "meta", ellipsize=True), top=7))
        return stack

    def _dismiss_warning_button(self, kind: str, title: str, detail: str) -> Gtk.Widget:
        btn = button("Dismiss", "ghost", lambda: self._dismiss_warning(kind, title, detail),
                     tooltip="Hide this warning")
        btn.set_valign(Gtk.Align.START)
        btn.set_margin_start(8)
        return btn

    def _dismiss_warning(self, kind: str, title: str, detail: str) -> None:
        if self.effort is None:
            return
        port_store.dismiss_notice(self.settings, self.effort.id, kind, title, detail)
        port_store.save_settings(self.settings)
        self.build_detail()

    def _warning_card(self, kind: str, title: str, detail: str,
                      link: Optional[Tuple[str, str]] = None, dismissible: bool = True) -> Gtk.Widget:
        """One layout for every dismissable warning: full width, text growing, Dismiss at the right."""
        card = box(False, 12, "warn-card")
        margins(card, bottom=14)
        tri = label("\u26a0", "warn-tri", selectable=False)
        tri.set_valign(Gtk.Align.START)
        card.append(tri)
        col = box(True, 2)
        col.set_hexpand(True)
        col.append(label(title, "semibold", wrap=True))
        if detail.strip():
            col.append(label(detail, "meta", wrap=True))
        if link is not None:
            text, url = link
            link_button = button(text, "ghost", lambda: open_uri(self, url))
            link_button.set_halign(Gtk.Align.START)
            col.append(margins(link_button, top=2))
        card.append(col)
        if dismissible:
            card.append(self._dismiss_warning_button(kind, title, detail))
        return card

    def _build_buildwatch_notice(self) -> Gtk.Widget:
        return self._warning_card(
            "buildwatch", "From Build Watch - may be outdated",
            "Build Watch has shut down, so this port's information may be outdated. It is shown "
            "because it was on the old Build Watch list. Ports on PortWatch take priority.",
            dismissible=False)

    def _build_unsupported(self) -> Optional[Gtk.Widget]:
        title = "This port has not been officially supported by this Launcher"
        detail = "Expect issues and wait for an update."
        if self.effort is not None and port_store.notice_dismissed(
                self.settings, self.effort.id, "unsupported", title, detail):
            return None
        return self._warning_card("unsupported", title, detail)

    def _build_recipe_notice(self) -> Optional[Gtk.Widget]:
        """The recipe's own caution, e.g. a port whose crashes are known and fixable."""
        notice = self.recipe.notice
        title = notice.title or ""
        detail = notice.text or ""
        if self.effort is not None and port_store.notice_dismissed(
                self.settings, self.effort.id, "recipe", title, detail):
            return None
        link = ((notice.link or notice.url), notice.url) if (notice.url or "").strip() else None
        return self._warning_card("recipe", title, detail, link=link)

    def _build_private_notice(self, effort) -> Gtk.Widget:
        return margins(label(
            f"{effort.name} is not published. The author's repository is not public, or GitHub has "
            "blocked it, so there is nothing to download. It cannot be installed or launched here, "
            "and nothing on your PC is changed.", "danger-text", wrap=True), bottom=10)

    def _build_nuked_notice(self, effort) -> Gtk.Widget:
        installed = port_store.port_exists(self.settings, effort.id)
        text = ("☣ NUKED — the repository is gone. Your install is untouched and still launches. "
                "You can change the repository link in Tools, or wait for an update."
                if installed else
                "☣ NUKED — the repository is gone, so this build cannot be downloaded. "
                "You can change the repository link in Tools, or wait for an update.")
        return margins(label(text, "danger-text", wrap=True), bottom=10)

    def _build_actions(self) -> Gtk.Widget:
        # Two visible rows, matching the Windows port card.
        outer = box(True, 0)

        def action_row() -> WrapRow:
            return WrapRow(8)

        primary_row = action_row()
        self.primary_row = primary_row
        self.primary = PrimaryButton("", self._primary_clicked)
        self.primary.widget.add_css_class("detail")
        primary_row.add(self.primary.widget)
        self.mods_button = primary_row.add(button("Mods", "secondary", self._open_port_mods,
                                  tooltip="The mods that work on this port, and what is installed"), False)
        self.no_mods_button = primary_row.add(
            button("Launch without mods", "secondary", self._launch_no_mods,
                   tooltip="Start this port with its mods folder ignored for this run"), False)
        self.cancel_button = primary_row.add(button("Cancel", "secondary", self._cancel_install), False)
        primary_row.add(button("Save manager", "secondary", self._open_save_manager,
                              tooltip="Keep, import, restore and share this port's saves"))
        pinned = (self.settings.favorite_port or "").lower() == self.effort.id.lower()
        primary_row.add(button("\u2605 Pinned" if pinned else "\u2606 Pin to Play", "ghost",
                               self._toggle_favorite, tooltip="Pin this port to the Play screen"))
        primary_row.add(margins(button("Tools", "ghost", self._open_tools), left=8))
        badge = box(False, 0, "runtime-chip")
        badge.set_valign(Gtk.Align.CENTER)
        self.runtime_badge = label("", "text", ellipsize=True, max_chars=26)
        badge.append(self.runtime_badge)
        badge.set_tooltip_text("How this port runs on Linux. Change it under Options \u2192 Runtime.")
        primary_row.add(margins(badge, left=8), not self.deck_layout)
        self._update_runtime_badge()
        outer.append(primary_row)
        outer.append(margins(divider(), top=0, bottom=8))

        secondary_row = action_row()
        self.secondary_row = secondary_row
        secondary_row.add(button("Open folder", "ghost",
                                 lambda: open_uri(self, paths.port_dir(self.settings, self.effort.id))))
        secondary_row.add(button("Desktop shortcut", "ghost", self._make_shortcut,
                                 tooltip="Put a shortcut on the Desktop that starts this port"))
        repo_url = _repo_web((self.recipe.web_url if self.recipe is not None else "")
                             or self.effort.repo or "")
        if repo_url:
            repo_button = self._repo_button(repo_url)
            repo_button.remove_css_class("secondary")
            repo_button.add_css_class("ghost")
            secondary_row.add(repo_button)
        prepared = bool(self.state is not None and self.state.shaders_prepared_at)
        self.prep_button = secondary_row.add(
            button("Prepare shaders again" if prepared else "Prepare shaders", "ghost", self._prepare_clicked),
            self._can_prepare())
        if self.settings.share_data is True and port_store.port_exists(self.settings, self.effort.id):
            secondary_row.add(button("Review", "ghost", self._open_review,
                                     tooltip="Post a public review of this port: a verdict, and the "
                                             "machine it ran on."))
        if runners.is_user_entry(self.effort.id):
            secondary_row.add(button("Edit runner", "ghost", self._edit_runner_clicked))
        self.log_toggle = secondary_row.add(button("Log", "ghost", self._toggle_log))
        self.log_toggle.set_sensitive(False)
        self.uninstall_button = secondary_row.add(
            button("Uninstall", "danger", self._uninstall_clicked),
            port_store.port_exists(self.settings, self.effort.id))
        outer.append(secondary_row)

        if self.state is not None and self.state.playtime_seconds >= 60:
            runs = self.state.runs
            outer.append(margins(label(f"{fmt_playtime(self.state.playtime_seconds)} played  \u00b7  "
                                      f"{runs} run{'' if runs == 1 else 's'}", "meta"), top=10, bottom=10))

        text, css = self._shader_note()
        if text:
            outer.append(margins(label(text, css, wrap=True), bottom=14))
        return outer

    def _shader_note(self) -> Tuple[str, str]:
        """(text, css class) for the shader line under the buttons, or ("", "") when not applicable."""
        if self.state is None or not self._can_prepare():
            return "", ""
        st = self.state
        if shaders.status(st) == "none":
            return ("Shaders are not prepared for this build. The first launch compiles them as it plays; "
                    "Prepare shaders does it in one go.", "meta")
        when = ago(parse_utc(st.shaders_prepared_at))
        if shaders.status(st) == "stale":
            return (f"Shaders were prepared {when} for {st.shaders_prepared_for or 'another build'}, but "
                    f"{st.installed_ref or 'another build'} is installed now, so they are out of date: "
                    "prepare them again.", "warn-text")
        return (f"Shaders prepared {when} for {st.installed_ref or 'this build'}.", "success-text")

    def _build_progress(self) -> Gtk.Widget:
        stack = margins(box(True, 0), bottom=10)
        stack.set_size_request(480, -1)
        stack.set_halign(Gtk.Align.START)
        self.bar = Bar()
        self.bar.set_visible(False)
        stack.append(self.bar.widget)
        self.phase_text = margins(label("", "meta", xalign=0.5, ellipsize=True), top=6)
        stack.append(self.phase_text)
        return stack

    def _build_band(self, e: Effort) -> Gtk.Widget:
        has_build = e.fps > 0
        is_buildwatch = bool(e.from_buildwatch and not e.from_portwatch)
        grid = Gtk.Grid()
        grid.set_column_homogeneous(True)
        fit = self._band_cell("FIT FOR THIS PC", str(e.fit) if has_build else "\u2013",
                              score.fit_label(e.fit) if has_build else "no playable build", has_build, True)
        cells = [fit]
        if not is_buildwatch:
            bar = Bar("bar4")
            bar.set_value(e.percent)
            bar.widget.set_size_request(120, -1)
            bar.widget.set_halign(Gtk.Align.START)
            margins(bar.widget, top=6, bottom=4)
            progress = self._band_cell("PROGRESS", f"{fmt1(e.percent)}%" if (e.percent or 0) > 0 else "\u2014",
                                       "to a finished port", True, False,
                                       bar.widget)
            cells.append(progress)
        speed = self._band_cell("SPEED", f"{fmt0(e.fps)} fps" if has_build else "\u2013",
                                "on the test rig" if has_build else "no playable build", has_build, False)
        cells.append(speed)
        graphics = self._band_cell("GRAPHICS", f"{fmt0(e.render * 100)}%" if has_build and e.render > 0 else "\u2013",
                                   score.render_label(e.render) if has_build else "no playable build", has_build,
                                   False)
        cells.append(graphics)
        has_memory = e.vram_gb > 0 or e.ram_gb > 0
        if e.vram_gb > 0:
            memory_value = f"{e.vram_gb:g} GB"
            memory_sub = (f"VRAM \u00b7 {e.ram_gb:g} GB RAM" if e.ram_gb > 0
                          else "VRAM used on the test rig")
        elif e.ram_gb > 0:
            memory_value = f"{e.ram_gb:g} GB"
            memory_sub = "RAM used on the test rig"
        else:
            memory_value, memory_sub = "\u2013", "not measured"
        memory = self._band_cell("MEMORY USE", memory_value, memory_sub, has_memory, False)
        cells.append(memory)
        if self.deck_layout:
            # Two columns at 1280x800; any fifth metric sits below them.
            grid.set_row_spacing(12)
            for index, cell in enumerate(cells):
                grid.attach(cell, index % 2, index // 2, 1, 1)
        else:
            for index, cell in enumerate(cells):
                grid.attach(cell, index, 0, 1, 1)
        stack = box(True, 0, "band")
        margins(stack, bottom=16)
        stack.append(grid)
        stack.append(margins(label(score.fit_reason(e, self.rig, e.fit), "meta", wrap=True), top=10))
        return stack

    def _band_cell(self, title, value, sub, strong, first, extra=None) -> Gtk.Widget:
        cell = box(True, 0, "band-cell")
        if first:
            cell.add_css_class("first")
        cell.append(field_label(title))
        v = label(value, "bigvalue")
        if not strong:
            v.add_css_class("muted")
        cell.append(v)
        if extra is not None:
            cell.append(extra)
        cell.append(margins(label(sub, "meta", "small", wrap=True), top=2))
        return cell

    def _build_update_box(self) -> Gtk.Widget:
        card = box(True, 0, "warn-card")
        margins(card, bottom=16)
        card.append(label("An update is available", "semibold"))
        installed = (update_checker.short(self.state.installed_ref) if self.state.installed_ref
                     else "an older release")
        card.append(margins(label(f"installed {installed} · latest {update_checker.short(self.row.latest_ref)}",
                                  "meta"), top=3, bottom=10))
        buttons = box(False, 8)
        buttons.append(button("Open release", "secondary",
                              lambda: open_uri(self, self.row.update_url or _repo_web(self.effort.repo))))
        go = PrimaryButton("Update now", self.install)
        buttons.append(go.widget)
        card.append(buttons)
        return card

    def _build_body(self, e: Effort) -> Gtk.Widget:
        narrow = bool(self.deck_layout) or bool(getattr(self, "_narrow_body", False))
        has_about = bool((e.summary or "").strip())
        has_pros = bool(e.highlights or e.blockers)
        side = self._build_side_card()
        side.set_valign(Gtk.Align.START)
        if not has_about and not has_pros:
            # No summary or lists to fill the left column: keep the card under the heading instead
            # of leaving it stranded across an empty gap.
            solo = box(True, 0)
            margins(solo, top=2)
            solo.append(label("ABOUT THIS BUILD", "h2"))
            if narrow:
                side.set_hexpand(True)
            else:
                side.set_size_request(520, -1)
                side.set_halign(Gtk.Align.START)
            solo.append(margins(side, top=8))
            return solo
        grid = box(narrow, 24)
        margins(grid, top=2)
        left = box(True, 0)
        left.set_hexpand(True)
        left.append(label("ABOUT THIS BUILD", "h2"))
        if has_about:
            left.append(margins(label(e.summary, wrap=True, max_chars=100), top=8))
        if has_pros:
            pros = box(False, 28)
            margins(pros, top=18)
            if e.highlights:
                works = self._build_list("WORKS", e.highlights)
                works.set_hexpand(True)
                pros.append(works)
            if e.blockers:
                limits = self._build_list("LIMITS", e.blockers)
                limits.set_hexpand(True)
                pros.append(limits)
            left.append(pros)
        grid.append(left)
        side.set_size_request(-1 if narrow else 280, -1)
        if narrow:
            side.set_hexpand(True)
            side.set_margin_top(16)
        grid.append(side)
        return grid

    def _build_list(self, header: str, lines: List[str]) -> Gtk.Box:
        stack = box(True, 0)
        stack.append(margins(label(header, "h2"), bottom=8))
        for line in lines[:4]:
            row = margins(box(False, 0), bottom=6)
            dash = label("–", "accent-text")
            dash.set_size_request(12, -1)
            dash.set_valign(Gtk.Align.START)
            row.append(dash)
            body = label(line, wrap=True)
            body.set_hexpand(True)
            row.append(body)
            stack.append(row)
        if len(lines) > 4:
            stack.append(margins(label(f"+{len(lines) - 4} more", "meta"), left=12))
        return stack

    def _build_side_card(self) -> Gtk.Widget:
        card = box(True, 0, "card")
        card.append(field_label("VERSION"))
        card.append(self._version_lines())
        if self._version_picker_applies():
            card.append(self._build_version_picker())
        elif self.recipe is not None:
            card.append(margins(label("This port installs a fixed package; there is no release list "
                                      "to choose from.", "meta", "tiny", wrap=True), top=6))
        card.append(margins(divider(), top=12, bottom=10))
        folder = self.settings.game_folder
        card.append(field_label("GAME FOLDER"))
        g = label(folder or "not set — open Settings and pick it", "mono", "tiny",
                  "warn-text" if not folder else "muted", wrap=True)
        card.append(margins(g, bottom=2))
        if self.scan is not None and self.scan.looks_like_game:
            card.append(label(f"{self.scan.file_count} files · {fmt0(self.scan.total_bytes / 1024 ** 3)} GB",
                              "meta", "tiny"))
        card.append(margins(divider(), top=12, bottom=10))
        card.append(field_label("RUNTIME"))
        rt, detail = self._runtime_text()
        card.append(label(rt, "meta", wrap=True))
        if detail:
            card.append(margins(label(detail, "meta", "tiny", wrap=True), top=2))
        card.append(margins(divider(), top=12, bottom=10))
        card.append(field_label("UPDATES"))
        card.append(label(self._update_text(), "meta", wrap=True))
        card.append(margins(divider(), top=12, bottom=10))
        card.append(field_label("STATE"))
        card.append(label(self._state_text(), "meta", wrap=True))
        return card

    def _version_lines(self) -> Gtk.Widget:
        stack = box(True, 2)
        installed = (self.state.installed_ref or "") if self.state is not None else ""
        latest = (self.row.latest_ref or "") if self.row is not None else ""
        stack.append(label(f"Installed: {update_checker.short(installed)}" if installed
                           else "Installed: not installed", "meta", "tiny"))
        stack.append(label(f"Latest: {update_checker.short(latest)}" if latest
                           else "Latest: not checked yet", "meta", "tiny"))
        pinned = self._pinned_tag()
        if pinned:
            variant = self._pinned_asset()
            suffix = f" · {self._variant_label(variant)}" if variant else ""
            stack.append(label(f"Pinned: {pinned}{suffix}", "meta", "tiny"))
        return stack

    def _update_text(self) -> str:
        r = self.row
        if r is None:
            return "No update information yet."
        pinned = self._pinned_tag()
        if pinned:
            variant = self._pinned_asset()
            suffix = f" · {self._variant_label(variant)}" if variant else ""
            return f"Pinned to {pinned}{suffix} · Latest follows releases"
        if r.update_state == CHECKING:
            return "Checking this port's repository…"
        if r.update_state == CURRENT:
            return f"{r.version_detail} · checked just now" if r.version_detail else "Up to date · checked just now"
        if r.update_state == AVAILABLE:
            return "A newer build is available above."
        return r.version_detail or "Not checked yet."

    # ---- the version picker: one release per port, pre-releases included -------------------

    def _pinned_tag(self) -> str:
        if self.effort is None:
            return ""
        versions = self.settings.port_versions or {}
        return str(versions.get(self.effort.id, "") or "").strip()

    def _pinned_asset(self) -> str:
        if self.effort is None:
            return ""
        assets = self.settings.port_assets or {}
        return str(assets.get(self.effort.id, "") or "").strip()

    def _set_pinned_tag(self, tag: str) -> None:
        if self.effort is None:
            return
        versions = self.settings.port_versions
        if not isinstance(versions, dict):
            versions = self.settings.port_versions = {}
        tag = (tag or "").strip()
        if tag:
            versions[self.effort.id] = tag
        else:
            versions.pop(self.effort.id, None)
        port_store.save_settings(self.settings)

    def _set_pinned_asset(self, asset: str) -> None:
        if self.effort is None:
            return
        assets = self.settings.port_assets
        if not isinstance(assets, dict):
            assets = self.settings.port_assets = {}
        asset = (asset or "").strip()
        if asset:
            assets[self.effort.id] = asset
        else:
            assets.pop(self.effort.id, None)
        port_store.save_settings(self.settings)

    @staticmethod
    def _variant_label(asset: str) -> str:
        """\"AMD · Windows\" for larpcity-amd-windows-1.4.zip, so a variant is readable."""
        name = os.path.splitext(os.path.basename(asset or ""))[0].lower()
        parts = []
        if "amd" in name:
            parts.append("AMD")
        if "nvidia" in name:
            parts.append("NVIDIA")
        if "arc" in name:
            parts.append("Intel Arc")
        elif "intel" in name:
            parts.append("Intel")
        if "linux" in name:
            parts.append("Linux")
        elif "windows" in name or "win64" in name or "win32" in name:
            parts.append("Windows")
        if "arm64" in name or "aarch64" in name:
            parts.append("ARM64")
        elif "x64" in name or "x86_64" in name or "amd64" in name:
            parts.append("x64")
        if "full" in name:
            parts.append("Full")
        if "update" in name and "full" not in name:
            parts.append("Update")
        if not parts:
            plain = os.path.splitext(os.path.basename(asset or ""))[0]
            return plain[:30] + "…" if len(plain) > 30 else plain
        return " · ".join(parts)

    def _version_picker_applies(self) -> bool:
        r = self.recipe
        return (r is not None and (r.source.type or "").strip().lower() == "release"
                and bool((r.repo or "").strip()))

    def _build_version_picker(self) -> Gtk.Widget:
        stack = box(True, 0)
        pinned = self._pinned_tag()
        pinned_asset = self._pinned_asset()
        dropdown = Gtk.DropDown.new_from_strings(["Latest"])
        dropdown.set_tooltip_text("Which release and build this port installs. Pre-releases and "
                                  "their AMD/NVIDIA, Windows/Linux variants are listed too.")
        dropdown.set_hexpand(True)
        stack.append(dropdown)

        hint = label("The next install takes the newest stable release and its default build. "
                     "Changing versions can break saves or settings.", "meta", "tiny", wrap=True)
        stack.append(margins(hint, top=6))

        self._version_dropdown = dropdown
        self._version_choices = [("", "")]
        channel = (self.recipe.source.tag or "").strip() if self.recipe is not None else ""
        newest = ("the newest release on this port's channel" if channel
                  else "the newest stable release")

        def selected() -> tuple:
            idx = dropdown.get_selected()
            if 0 <= idx < len(self._version_choices):
                return self._version_choices[idx]
            return ("", "")

        def sync() -> None:
            tag, asset = selected()
            variant = f" · {self._variant_label(asset)}" if asset else ""
            installed = (self.state.installed_ref or "") if self.state is not None else ""
            if not tag:
                hint.set_text(f"The next install takes {newest} and its default build. Changing "
                              "versions can break saves or settings.")
            elif installed and tag.lower() == installed.lower():
                hint.set_text(f"{tag}{variant} is installed. Pick another release to update to it; "
                              "changing versions can break saves or settings.")
            else:
                hint.set_text(f"Pinned to {tag}{variant}. Launch becomes Update: it installs this "
                              "build. Changing versions can break saves or settings; a backup is "
                              "taken first.")
            # The Launch button turns into Update for the chosen release.
            self._update_actions()

        def changed(_dd, _param):
            if self._version_filling:
                return
            tag, asset = selected()
            self._set_pinned_tag(tag)
            # Latest means the recipe decides the build again; a release keeps the chosen variant.
            self._set_pinned_asset(asset if tag else "")
            sync()

        dropdown.connect("notify::selected", changed)
        sync()

        effort_id = self.effort.id
        repo = self.recipe.repo

        def done(items) -> None:
            # The user may have picked another port while GitHub was answering.
            if (self.effort is None or self.effort.id != effort_id
                    or self._version_dropdown is not dropdown):
                return
            self._version_filling = True
            try:
                model = dropdown.get_model()
                labels = []
                pattern = (self.recipe.source.asset or "*") if self.recipe is not None else "*"
                channel = (self.recipe.source.tag or "").strip() if self.recipe is not None else ""
                for item in items:
                    # A channel recipe (Larpcity on Linux) must stay on its own channel: a pinned
                    # Windows tag would otherwise put a Windows build over the Linux install.
                    if channel and not hardlinker.glob_match(item["tag"], channel):
                        continue
                    names = [str(n) for n in item.get("assets") or []]
                    assets = [n for n in names if hardlinker.glob_match(n, pattern)]
                    full = [n for n in assets if "dropin" not in n.lower()]
                    if full:
                        assets = full
                    if not assets:
                        # A single renamed zip is still the build (#211).
                        zips = [n for n in names if n.lower().endswith(".zip")]
                        assets = zips if len(zips) == 1 else []
                    if not assets:
                        continue
                    when = ""
                    if item.get("published"):
                        try:
                            when = " · " + _dt.datetime.fromisoformat(
                                item["published"].replace("Z", "+00:00")).astimezone().strftime("%d %b %Y")
                        except ValueError:
                            when = ""
                    for asset in assets:
                        variant = f" · {self._variant_label(asset)}" if len(assets) > 1 else ""
                        labels.append(item["tag"] + variant
                                      + (" · pre-release" if item.get("prerelease") else "") + when)
                        self._version_choices.append((item["tag"], asset))
                if labels:
                    model.splice(model.get_n_items(), 0, labels)
                if pinned:
                    match = next((i for i, (t, a) in enumerate(self._version_choices)
                                  if t.lower() == pinned.lower()
                                  and (not pinned_asset or a.lower() == pinned_asset.lower())), None)
                    if match is None:
                        match = next((i for i, (t, _a) in enumerate(self._version_choices)
                                      if t.lower() == pinned.lower()), None)
                    if match is None:
                        # A release GitHub no longer lists still has to show as the chosen one.
                        variant = f" · {self._variant_label(pinned_asset)}" if pinned_asset else ""
                        self._version_choices.append((pinned, pinned_asset))
                        model.splice(model.get_n_items(), 0, [pinned + variant + " · pinned"])
                        match = len(self._version_choices) - 1
                    dropdown.set_selected(match)
            finally:
                self._version_filling = False
            sync()

        background(lambda: update_checker.releases(repo), done, lambda _ex: None)
        return stack

    def _state_text(self) -> str:
        line = {"NotInstalled": "Not installed", "Ready": "Ready to launch", "Running": "Running",
                "Stopped": "Stopped", "Failed": "Last install failed",
                "Cancelled": "Install cancelled"}.get(self.state.phase, self.state.phase)
        at = self.state.installed_at_dt()
        if at is not None:
            line += " · installed " + ago(at)
        if self.state.installed_ref:
            line += "\n" + update_checker.short(self.state.installed_ref)
        return line

    # ---------------------------------------------------------------------------------- runtime

    def _runtime_mode(self) -> str:
        return port_store.runtime_mode(self.options)

    def _resolved_exe(self) -> Optional[str]:
        if self.effort is None or self.recipe is None:
            return None
        exe = install_engine.resolve_path(self.settings, self.effort.id, self.recipe.run.exe)
        if exe and os.path.isfile(exe):
            return exe
        return self.state.exe if self.state.exe and os.path.isfile(self.state.exe) else None

    def _will_use_proton(self) -> Optional[bool]:
        mode = self._runtime_mode()
        exe = self._resolved_exe()
        if exe:
            return proton.needs_proton(exe, mode)
        if mode in ("proton", "native"):
            return mode == "proton"
        if not self.recipe or not self.recipe.run.exe.strip():
            return None
        return self.recipe.run.exe.lower().endswith(proton.WINDOWS_EXTENSIONS)

    def _runtime_text(self):
        use = self._will_use_proton()
        mode = self._runtime_mode()
        suffix = "" if mode == "auto" else f" (forced: {mode})"
        if use is None:
            return "Decided at launch from the executable" + suffix, ""
        if not use:
            return "Native Linux" + suffix, "Runs directly, without Proton."
        if self.protons is None:
            return "Proton · detecting…" + suffix, ""
        p = proton.pick_proton(self.settings, self.protons)
        if p is None:
            return "Proton · not installed" + suffix, "Install Proton Experimental in Steam, then Rescan in Settings."
        container = (p.runtime.name if p.runtime and p.runtime.present and self.settings.proton_use_slr
                     else "no container")
        pfx = os.path.join(paths.compat_dir(self.settings, self.effort.id), "pfx")
        prefix = "prefix ready" if os.path.isdir(pfx) else "prefix is created on first launch"
        return f"Proton · {p.name}{suffix}", f"{p.version or '?'} · {container} · {prefix}"

    def _update_runtime_badge(self) -> None:
        if self.runtime_badge is None:
            return
        text, detail = self._runtime_text()
        self.runtime_badge.set_text(text)
        self.runtime_badge.get_parent().set_tooltip_text(
            (detail + "\n" if detail else "") + "How this port runs on Linux. Change it under Options → Runtime.")

    # ---------------------------------------------------------------------------------- options

    def _build_options(self) -> None:
        header = box(False, 0)
        h = label("OPTIONS · APPLIED AT LAUNCH", "h2")
        h.set_hexpand(True)
        header.append(h)
        self.copy_log_button = button("Copy log", "ghost", lambda: self.log and copy_text(self, "\n".join(self.log)))
        self.copy_log_button.set_sensitive(bool(self.log))
        header.append(self.copy_log_button)
        self.detail.append(header)

        rt = margins(box(False, 10), top=4, bottom=14)
        rt.append(label("Runtime", "mono12"))
        drop = Gtk.DropDown.new_from_strings([t for _k, t in RUNTIME_CHOICES])
        mode = self._runtime_mode()
        drop.set_selected(next(i for i, (k, _t) in enumerate(RUNTIME_CHOICES) if k == mode))

        def changed(d, _p):
            key = RUNTIME_CHOICES[d.get_selected()][0]
            if key == "auto":
                self.options.pop(RUNTIME_KEY, None)
            else:
                self.options[RUNTIME_KEY] = key
            port_store.save_options(self.settings, self.effort.id, self.options)
            self._update_runtime_badge()
        drop.connect("notify::selected", changed)
        rt.append(drop)
        rt.append(label("Auto picks Proton for Windows (.exe / PE) builds and runs Linux builds natively.", "meta",
                        wrap=True))
        self.detail.append(rt)

        self.flag_search = Gtk.SearchEntry()
        self.flag_search.set_placeholder_text("Search options")
        self.flag_search.set_hexpand(True)
        self.flag_search.connect("search-changed", lambda _e: self._fill_flags())
        self.detail.append(margins(self.flag_search, top=2, bottom=2))

        self.options_host = margins(box(True, 0), top=4)
        self.detail.append(self.options_host)
        self._fill_flags()

    def _fill_flags(self) -> None:
        _clear(self.options_host)
        if not self.flags:
            self.options_host.append(label("No documented flags found for this build.", "muted"))
            return
        needle = (self.flag_search.get_text() if getattr(self, "flag_search", None) is not None else "").strip().lower()
        matches = [f for f in self.flags
                   if not needle or needle in (f.label or "").lower() or needle in (f.key or "").lower()
                   or needle in (f.desc or "").lower()]
        if not matches:
            self.options_host.append(label(f"No option matches “{needle}”.", "muted", wrap=True))
            return
        for f in matches:
            self.options_host.append(self._flag_row(f, self.effort))

    def _flag_row(self, flag: FlagOption, effort: Effort) -> Gtk.Widget:
        stack = margins(box(True, 0), bottom=12)
        line = box(False, 8)
        cb = Gtk.CheckButton()
        cb.set_child(label(flag.label or flag.key, "mono12", selectable=False))
        cb.set_active(flag.is_checked)
        if flag.desc.strip():
            cb.set_tooltip_text(flag.desc)
        cb.set_hexpand(True)
        line.append(cb)
        entry = None
        if flag.kind != "Switch":
            entry = Gtk.Entry()
            entry.set_text(flag.value or "")
            entry.set_size_request(150, -1)
            entry.set_hexpand(False)
            entry.set_sensitive(flag.is_checked)

            def value_changed(e):
                flag.value = e.get_text()
                self.options[flag.key + ":value"] = e.get_text()
                port_store.save_options(self.settings, effort.id, self.options)
            entry.connect("changed", value_changed)
            line.append(entry)

        def toggled(b):
            on = b.get_active()
            flag.is_checked = on
            self.options[flag.key] = "1" if on else "0"
            port_store.save_options(self.settings, effort.id, self.options)
            if entry is not None:
                entry.set_sensitive(on)
        cb.connect("toggled", toggled)
        stack.append(line)
        if flag.desc.strip():
            stack.append(margins(label(flag.desc, "meta", wrap=True, max_chars=90), top=3, left=24))
        return stack

    def _build_log(self) -> Gtk.Widget:
        self.log_view = text_view("log")
        self.log_scroll = scrolled(self.log_view, h=True)
        self.log_scroll.set_size_request(-1, 168)
        self.log_scroll.add_css_class("logframe")
        margins(self.log_scroll, top=14)
        self.log_scroll.set_visible(self.log_visible)
        return self.log_scroll

    def _rescan_flags(self) -> None:
        effort, recipe = self.effort, self.recipe
        if effort is None or recipe is None:
            return

        def done(readme):
            if self.effort is not effort or self.recipe is not recipe:
                return
            if not readme or not readme.strip():
                if not port_store.flag_cache_exists(self.settings, effort.id):
                    port_store.save_flag_cache(self.settings, effort.id, recipe.flags)
                return
            merged = flag_scanner.scan(recipe, readme)
            self.flags = merged
            for f in self.flags:
                f.is_checked = (self.options[f.key] == "1" if f.key in self.options
                                else f.default == "1" or (f.kind == "Env" and bool((f.default or "").strip())))
                if f.kind != "Switch" and not (f.value or "").strip():
                    f.value = f.default
            port_store.save_flag_cache(self.settings, effort.id, self.flags)
            if self.options_host is not None:
                self._fill_flags()
        background(lambda: flag_scanner.fetch_readme(recipe), done)

    # ================================================================================== actions

    def _primary_clicked(self) -> None:
        if (self.effort is not None and not self.state.is_ready
                and (self.recipe is None or (self.recipe.source.type or "") == "manual"
                     or not recipe_store.has_recipe(self.effort.id))):
            link = ((self.recipe.homepage or self.recipe.web_url) if self.recipe is not None else "") or \
                   _repo_web(self.effort.repo or "")
            if link:
                open_uri(self, link)
            return
        self._primary_install_or_launch()

    def _primary_install_or_launch(self) -> None:
        if self.effort is None or self.recipe is None:
            return
        if self.running:
            self.stop_current_process()
            return
        if self.busy:
            return
        pin = self._pinned_tag()
        installed = (self.state.installed_ref or "") if self.state is not None else ""
        if (pin and port_store.port_exists(self.settings, self.effort.id)
                and pin.lower() != installed.lower()):
            def answer(ok: bool) -> None:
                if ok:
                    self.install()
            confirm(self, f"Change {self.effort.name} from "
                          f"{update_checker.short(installed or 'the installed release')} to {pin}?",
                    "Changing versions can break saves, settings or the install. A save backup is "
                    "taken before the install.", "Change version", answer)
            return
        if (not self.state.is_ready and not self.state.can_launch) or self.state.phase in ("Failed", "Cancelled",
                                                                                            "NotInstalled"):
            self.install()
            return
        self.launch()

    def _cancel_install(self) -> None:
        if self.install_cancel is not None:
            self.install_cancel.cancel()

    # ---------------------------------------------------------------------------------- 1.1 actions

    def _can_prepare(self) -> bool:
        if self.effort is None or self.recipe is None or not self.state.is_ready:
            return False
        return shaders.available(self.settings, self.effort.id, self.recipe)

    def _prepare_clicked(self) -> None:
        if self.prep is not None and not self.prep.finished:
            self.prep.stop()
            return
        if self.effort is None or self.recipe is None or self.prep_button is None:
            return
        self.prep_button.set_label("Stop shaders")
        if (self.effort.id or "").lower() == "pengvin":
            try:
                install_engine.ensure_pengvin_game_names(
                    paths.game_dir(self.settings, self.effort.id), self.append_log)
            except OSError as ex:
                self.append_log("Could not prepare PengVIn's game folder names: " + str(ex))
        prep = shaders.ShaderPrep(self.settings, self.effort.id, self.recipe,
                                  lambda line: ui(self.append_log, line),
                                  lambda status: ui(self._shader_status, status))
        self.prep = prep
        task = activity.start("Preparing shaders for " + self.effort.name, "Warming shaders…")
        self._prep_task = task
        self._prep_status = ""
        try:
            prep.start()
        except Exception as ex:  # noqa: BLE001
            self.prep = None
            if self._prep_task == task:
                self._prep_task = None
            activity.fail(task, str(ex))
            self.prep_button.set_label("Prepare shaders")
            self.set_status(str(ex))
            return
        GLib.timeout_add(500, self._watch_shader_prep, prep)

    def _watch_shader_prep(self, prep) -> bool:
        if self.prep is not prep:
            return False
        if not prep.finished:
            return True
        self.prep = None
        if self._prep_task is not None:
            task = self._prep_task
            self._prep_task = None
            status_text = self._prep_status or ""
            lower = status_text.lower()
            if prep.exit_code == 0:
                activity.complete(task, "Shader warm-up finished")
            elif "stopped" in lower or "cancel" in lower:
                activity.cancel(task, status_text or "Shader warm-up stopped")
            else:
                activity.fail(task, status_text or "Shader warm-up failed")
        if prep.exit_code == 0 and self.state is not None and self.effort is not None:
            # The caches belong to the build that was warm: record which one, so an update can
            # say they are out of date.
            self.state.shaders_prepared_for = self.state.installed_ref or ""
            self.state.shaders_prepared_at = utc_iso()
            port_store.save_state(self.settings, self.effort.id, self.state)
            if self._is_current(self.effort):
                self.build_detail()
        if self.prep_button is not None:
            self.prep_button.set_label("Prepare shaders")
        if self.bar is not None:
            self.bar.set_visible(False)
        if self.phase_text is not None and self.phase_text.get_text().lower().startswith(("warming", "paused")):
            self.phase_text.set_visible(False)
        return False

    def _shader_status(self, text: str) -> None:
        self._prep_status = text
        if self._prep_task is not None:
            activity.update(self._prep_task, text)
        self.set_status(text)
        if self.phase_text is not None:
            self.phase_text.set_text(text)
            self.phase_text.set_visible(True)
            self.phase_text.remove_css_class("danger-text")
        if self.bar is not None:
            self.bar.set_visible(True)
            self.bar.set_indeterminate(True)

    def _load_live(self, port_id: str) -> None:
        try:
            port = board.counts(self.settings, port_id)
        except Exception:  # noqa: BLE001 - a board that is down is a board that is down
            port = None
        ui(self._show_live, port_id, port)

    def _show_live(self, port_id: str, port) -> None:
        if self.live_label is None or self.effort is None or self.effort.id != port_id:
            return
        if port is None:
            self.live_label.set_text("the board could not be reached")
            return
        playing = int(port.get("playing") or 0)
        reviews = int(port.get("reviews") or 0)
        verdict = port.get("verdict")
        parts = ["nobody in this port right now" if playing == 0 else
                 ("1 person in this port" if playing == 1 else f"{playing} people in this port")]
        if reviews and verdict is not None:
            parts.append(f"{reviews} review{'' if reviews == 1 else 's'} · {verdict:.1f}/5")
        else:
            parts.append("no reviews yet")
        self.live_label.set_text("   ·   ".join(parts))

    def _open_review(self) -> None:
        """One review window for the port on screen, tagged with the build it is installed at."""
        if self.effort is None:
            return
        from .review_dialog import ReviewDialog
        state = self.state or port_store.load_state(self.settings, self.effort.id)
        ReviewDialog(self.get_application(), self.settings, self.effort.id, self.effort.name,
                     state.installed_ref, lambda _ok: self.build_detail()).present()

    def _toggle_favorite(self) -> None:
        if self.effort is None:
            return
        self.settings.favorite_port = (None if self.settings.favorite_port == self.effort.id
                                       else self.effort.id)
        port_store.save_settings(self.settings)
        self.build_detail()
        self._refresh_play()

    def _make_shortcut(self) -> None:
        from ..services import desktop_shortcut
        ok, message = desktop_shortcut.create(self.settings, self.effort.id,
                                              "Play " + self.effort.name)
        self.set_status(("Saved to " if ok else "") + message)

    def _open_save_manager(self) -> None:
        if self.effort is None or self.recipe is None:
            return
        try:
            from .save_manager_window import SaveManagerWindow
            dlg = SaveManagerWindow(self, self.settings, self.effort, self.recipe)
            dlg.present()
        except Exception as ex:  # noqa: BLE001
            self.set_status("Could not open the save manager: " + str(ex))

    def _open_port_mods(self) -> None:
        if self.effort is None:
            return
        # The Mods tab's own cards, already limited to this port.
        self.stack.set_visible_child_name("mods")
        self.mods_page.show_port(self.effort.id)

    def _open_tools(self) -> None:
        if self.effort is None or self.recipe is None:
            return
        try:
            dlg = ToolsWindow(self, self.settings, self.effort, self.recipe, self.state, self.scan,
                              lambda line: self.append_log(line), self.busy or self.running)
            dlg.connect("close-request", lambda *_: (self.build_detail(), False)[1])
            dlg.present()
        except Exception as ex:  # noqa: BLE001
            self.set_status("Could not open Tools: " + str(ex))

    def _add_runner_clicked(self) -> None:
        RunnerWindow(self, [r.effort.id for r in self.rows], None,
                     on_saved=lambda: self.load_ports(False, notify=False)).present()

    def _edit_runner_clicked(self) -> None:
        if self.effort is None:
            return
        entry = runners.find(self.effort.id)
        if entry is None:
            return
        RunnerWindow(self, [r.effort.id for r in self.rows], entry,
                     on_saved=lambda: self.load_ports(False, notify=False)).present()

    def _queue_name(self, pid: str) -> str:
        row = self._row_for_id(pid)
        if row is not None:
            return row.name
        return pid

    def _open_queue_window(self, queue: List[str], verb: str) -> None:
        if self._queue_window is not None:
            try:
                self._queue_window.finish()
            except Exception:  # noqa: BLE001
                pass
        self._queue_window = InstallQueueWindow(
            self, queue, verb, self._queue_name, self._queue_pause,
            self._queue_skip, self._queue_abort)
        self._queue_window.connect("destroy", lambda *_: None)
        self._queue_window.present()

    def _queue_pause(self) -> bool:
        self._queue_paused = not self._queue_paused
        return self._queue_paused

    def _queue_skip(self) -> None:
        if self.install_cancel is not None:
            self.install_cancel.cancel()

    def _queue_abort(self) -> None:
        self._queue_stop = True
        self.queued.clear()
        self.update_queued.clear()
        if self.install_cancel is not None:
            self.install_cancel.cancel()
        self._queue_running = False
        self._queue_paused = False
        self.set_status("Queue stopped.")

    def _finish_queue(self, done_message: str) -> None:
        self._queue_running = False
        self._queue_paused = False
        self._queue_stop = False
        self.set_status(done_message)
        if self._queue_window is not None:
            window, self._queue_window = self._queue_window, None
            try:
                window.finish()
            except Exception:  # noqa: BLE001
                pass

    def _queue_ready(self) -> bool:
        if self._queue_stop:
            self._finish_queue("Queue stopped.")
            return False
        if self._queue_paused:
            GLib.timeout_add(200, lambda: (self._install_next_queued() if self.verb_is_install else
                                           self._update_next_queued(), False)[1])
            return False
        return True

    verb_is_install = True

    def _install_all_clicked(self) -> None:
        if self.busy or self.running:
            return
        todo = [r.effort.id for r in self.rows
                if not port_store.load_state(self.settings, r.effort.id).is_ready
                and not getattr(r.effort, "repo_gone", False)
                and (r.effort.repo or "").strip()
                and recipe_store.has_recipe(r.effort.id)]
        if not todo:
            self.set_status("Every port that can be installed is already installed.")
            return
        skipped = sum(1 for r in self.rows
                      if not port_store.load_state(self.settings, r.effort.id).is_ready) - len(todo)
        skip_note = f"\n\n{count_text(skipped, 'port')} are skipped: no repository or no install recipe." \
            if skipped > 0 else ""
        confirm(self, "Install all ports?",
                f"Install {count_text(len(todo), 'port')} one after another?\n\nEach one downloads or builds "
                "in turn; the queue window lets you pause, skip, reorder or stop it." + skip_note,
                "Start installing", lambda ok: self._start_install_queue(todo) if ok else None)

    def _start_install_queue(self, todo: List[str]) -> None:
        self.queued = list(todo)
        self.update_queued = []
        self._queue_running = True
        self._queue_stop = False
        self._queue_paused = False
        self.verb_is_install = True
        self._open_queue_window(self.queued, "Install")
        self.set_status("Installing " + count_text(len(todo), "port") + ", one at a time.")
        self._install_next_queued()

    def _install_next_queued(self) -> None:
        if self.busy or self.running:
            return
        if not self._queue_ready():
            return
        while self.queued:
            pid = self.queued.pop(0)
            row = self._row_for_id(pid)
            if row is None or port_store.load_state(self.settings, pid).is_ready:
                continue
            if self._queue_window is not None:
                self._queue_window.set_current(row.name, len(self.queued))
                self._queue_window.set_progress(None, f"Starting {row.name}…")
                self._queue_window._refresh_list()
            self._select(row)
            self.install(on_finished=self._install_next_queued)
            return
        self._finish_queue("Install queue finished.")

    def _update_all_clicked(self) -> None:
        if self.busy or self.running:
            self.set_status("Stop the port first, then update." if self.running
                            else "An install is already running; wait for it to finish.")
            return
        if self.ports_checking:
            self.set_status("An update check is already running.")
            return
        if self.ports_checked == 0 or self.ports_unknown > 0:
            self._manual_update_check = True

            def after_check():
                self._manual_update_check = False
                self._start_update_queue()
            self.check_port_updates(on_done=after_check)
            return
        self._start_update_queue()

    def _start_update_queue(self) -> None:
        if self.busy or self.running:
            return
        outdated = [r.effort.id for r in self.rows
                    if r.needs_update and port_store.port_exists(self.settings, r.effort.id)]
        if not outdated:
            self.set_status("Every installed port is up to date.")
            return
        names = ", ".join(self._queue_name(pid) for pid in outdated[:5])
        if len(outdated) > 5:
            names += ", …"
        confirm(self, f"Update {count_text(len(outdated), 'port')}?",
                f"Update {names} one after another?\n\nEach update downloads or builds in turn; the queue "
                "window lets you pause, skip, reorder or stop it.",
                "Start updating", lambda ok: self._start_update_queue_go(outdated) if ok else None)

    def _start_update_queue_go(self, outdated: List[str]) -> None:
        self.update_queued = list(outdated)
        self.queued = []
        self._queue_running = True
        self._queue_stop = False
        self._queue_paused = False
        self.verb_is_install = False
        self._open_queue_window(self.update_queued, "Update")
        self.set_status("Updating " + count_text(len(outdated), "port") + ", one after another.")
        self._update_next_queued()

    def _update_next_queued(self) -> None:
        if self.busy or self.running:
            return
        if not self._queue_ready():
            return
        while self.update_queued:
            pid = self.update_queued.pop(0)
            row = self._row_for_id(pid)
            if row is None or not row.needs_update or not port_store.port_exists(self.settings, pid):
                continue
            if self._queue_window is not None:
                self._queue_window.set_current(row.name, len(self.update_queued))
                self._queue_window.set_progress(None, f"Starting {row.name}…")
                self._queue_window._refresh_list()
            self.port_list.select_row(row.row)
            if self.effort is not row.effort:
                self._select(row)
            self.install(on_finished=self._update_next_queued)
            return
        self._finish_queue("Update queue finished.")

    def _row_for_id(self, pid: str) -> Optional[PortRow]:
        return next((r for r in self.rows if r.effort.id == pid), None)

    # ---------------------------------------------------------------------------------- install

    def install(self, on_finished: Optional[Callable[[], None]] = None) -> None:
        if self.busy:
            return
        effort, recipe, row = self.effort, self.recipe, self.row
        if effort is None or recipe is None:
            return
        if not self.settings.game_folder or not os.path.isdir(self.settings.game_folder):
            self.set_status("Set your GTA VI folder in Settings first.")
            return

        # Blocking pre-flight: a full disk used to fail halfway through a build.
        need = 15 if "git" in (recipe.source.type or "").lower() else 12
        free = fs_util.free_gb(paths.workspace(self.settings))
        if 0 <= free < need:
            message = (f"Not enough space on the ports drive: about {need} GB is needed and "
                       f"{free:.1f} GB is free. Free some space, or move the ports folder in Settings.")
            self.set_status(message)
            inform(self, "Not enough space", message)
            return

        # Work on a copy of the state: the user may select another port while this runs.
        state = port_store.load_state(self.settings, effort.id)
        was_installed = state.is_ready or state.can_launch
        phase_before = state.phase
        state.phase = "Fetching"
        port_store.save_state(self.settings, effort.id, state)

        # An update or reinstall can replace the port's files; the saves get a backup first.
        try:
            item = save_manager.backup(self.settings, effort.id, recipe, "before update",
                                       self.settings.auto_save_keep)
            if item is not None:
                self.append_log(f"Save backup kept before the update: {item.size_text}.")
        except Exception as ex:  # noqa: BLE001
            self.append_log("Could not back up the saves before the update: " + str(ex))

        self.busy = True
        self.installing_id = effort.id
        cancel = self.install_cancel = CancelToken()
        self.log, self.log_chars = [], 0
        self.log_visible = False
        self.append_log(f"Installing {effort.name} from {effort.repo}")
        self._update_actions()
        task = activity.start(("Updating " if was_installed else "Installing ") + effort.name,
                              "Preparing the download…")
        engine = InstallEngine(self.settings, effort, recipe)

        def progress(p: InstallProgress):
            def apply():
                current = self._row_for(effort) or row
                self.install_progress = p
                if current is not None:
                    current.set_phase(p.phase)
                    # The bar stays on the installing row even after the user clicks elsewhere.
                    active = p.phase not in ("Ready", "Failed", "Cancelled")
                    current.set_install_progress(active, (p.percent or 0) / 100.0, p.detail)
                activity.update(task, p.detail, p.percent)
                if self._queue_window is not None:
                    self._queue_window.set_progress(p.percent, p.detail)
                if self._is_current(effort):
                    self._update_progress(p)
            ui(apply)

        def finish():
            self.busy = False
            current = self._row_for(effort) or row
            if current is not None:
                current.set_install_progress(False, 0.0)
            self.install_progress = None
            self.installing_id = None
            self.install_cancel = None
            self._save_install_log(effort)
            self.port_sizes.pop(effort.id, None)
            self._load_port_sizes()
            if self._is_current(effort):
                self._update_actions()
            if on_finished is not None:
                on_finished()

        def done(new_state: PortState):
            self._flush_queue()
            activity.complete(task, ("Updated to " if was_installed else "Installed ")
                              + (getattr(engine, "release_tag", "") or effort.name))
            port_store.save_state(self.settings, effort.id, new_state)
            current = self._row_for(effort) or row
            if current is not None:
                current.update(new_state)
            if self._is_current(effort):
                self.state = new_state
                self._rescan_flags()
                self._update_progress(InstallProgress("Ready", 100, "Installed · " + ago(new_state.installed_at_dt())))
                self.set_status(f"{effort.name} is installed.")
                if self.uninstall_button is not None:
                    self.secondary_row.show_item(self.uninstall_button, True)
                if current is not None:
                    current.set_unknown()
                self._update_runtime_badge()
                self.check_port_updates()
            else:
                self.set_status(f"{effort.name} finished installing.")
            if was_installed:
                self._show_port_update_notes(effort, engine)
            finish()

        def failed(ex: BaseException):
            self._flush_queue()
            cancelled = isinstance(ex, OperationCancelled)
            if cancelled:
                activity.cancel(task, "Cancelled")
            else:
                activity.fail(task, str(ex))
            state.fail_install("Cancelled." if cancelled else str(ex), phase_before)
            port_store.save_state(self.settings, effort.id, state)
            current = self._row_for(effort) or row
            if current is not None:
                current.update(state)
            self.log_visible = True
            self.append_log("Cancelled." if cancelled else "FAILED: " + str(ex))
            if self._is_current(effort):
                self.state = state
                self._update_progress(InstallProgress(state.phase, None, state.last_error or ""))
                if cancelled:
                    if state.is_ready:
                        self.set_status("Update cancelled. The installed build still runs.")
                else:
                    failure = failure_classifier.install(str(ex))
                    self.set_status(("Update failed - the installed build still runs: " + failure.reason)
                                    if state.is_ready else "Install failed: " + failure.reason)
                    self.append_log("Why: " + failure.explanation)
                    self.append_log("Fix: " + failure.advice)
                    if failure.offer_issue:
                        self._explain_failure(str(ex))
                        self._offer_issue("Install failed", effort, str(ex))
                    else:
                        self._show_install_failure(effort, str(ex), failure)
            finish()

        background(lambda: engine.install(state, progress, lambda line: self.enqueue(line), cancel), done, failed)

    def _show_port_update_notes(self, effort: Effort, engine: InstallEngine) -> None:
        """After a port updated: its release notes, rendered from markdown."""
        try:
            tag = (getattr(engine, "release_tag", "") or "").strip()
            notes = pending_notes.PendingNotes(tag=tag,
                                               notes=getattr(engine, "release_notes", "") or "",
                                               url=getattr(engine, "release_url", "") or "")
            WhatsNewWindow(self, notes, eyebrow="PORT UPDATED",
                           title=f"What's new in {effort.name}",
                           subtitle=f"Updated to {tag}" if tag else "Here is what changed.").present()
        except Exception as ex:  # noqa: BLE001 - a missing popup must not undo the update
            debug_log.write("app", f"port update notes: {ex}")

    def check_port_updates(self, on_done: Optional[Callable[[], None]] = None) -> None:
        installed = []
        for r in self.rows:
            st = port_store.load_state(self.settings, r.effort.id)
            if st.is_ready or st.can_launch:
                installed.append((r, st))
            else:
                r.set_unknown()
        self.ports_checked = self.ports_outdated = self.ports_unknown = 0
        if not installed:
            self._update_summary()
            if on_done:
                on_done()
            return
        for r, _st in installed:
            r.set_checking()
        self.ports_checking = True
        self._show_check(True, f"Checking {len(installed)} installed ports…")
        self.set_status(f"Checking {len(installed)} installed ports for updates…")
        task = activity.start("Checking for port updates", f"Checking {len(installed)} installed ports…")
        settings = self.settings

        def one(r: PortRow, st: PortState):
            recipe = recipe_store.load(r.effort.id)
            pin = str((settings.port_versions or {}).get(r.effort.id, "") or "").strip()
            if pin:
                # A pinned port is not behind: it installs the release the user chose.
                return r, update_checker.UpdateStatus(False, st.installed_ref, pin, "",
                                                      f"{pin} · pinned", "Pinned to " + pin), False
            if not recipe.repo.strip():
                return r, None, True
            status = update_checker.check(r.effort, recipe, st, paths.port_dir(settings, r.effort.id))
            return r, status, False

        def apply(item):
            r, status, no_repo = item
            if status is None:
                r.set_unknown()
                self.ports_unknown += 1
            else:
                r.set_update(status.available, status.url, status.latest_ref, status.version_line,
                             status.version_detail)
                if status.available:
                    self.ports_outdated += 1
            self.ports_checked += 1
            activity.update(task, f"Checked {self.ports_checked} of {len(installed)} ports",
                            min(100.0, self.ports_checked * 100.0 / max(1, len(installed))))
            debug_log.write("updates", f"{r.effort.id}: " + ("could not check" if status is None else
                                                             ("behind · " if status.available else "current · ")
                                                             + status.version_line))
            if self._is_current(r.effort) and not self.busy and not self.running:
                self.build_detail()

        def work():
            with ThreadPoolExecutor(max_workers=3) as pool:
                futures = [pool.submit(one, r, st) for r, st in installed]
                for f in futures:
                    try:
                        ui(apply, f.result())
                    except Exception:  # noqa: BLE001
                        pass

        def done(_):
            self.ports_checking = False
            self._show_check(False, None)
            activity.complete(task, f"{self.ports_checked} port(s) checked · {self.ports_outdated} need update"
                              + (f" · {self.ports_unknown} unknown" if self.ports_unknown else ""))
            self._update_summary()
            debug_log.write("updates", f"ports: checked={self.ports_checked} behind={self.ports_outdated} "
                                       f"unknown={self.ports_unknown}")
            if self.settings.auto_update_ports and not self._manual_update_check and not self._queue_running:
                self._auto_update_ports()
            if on_done:
                on_done()
        background(work, done, lambda _ex: done(None))

    def _auto_update_ports(self) -> None:
        if self._queue_running or self.auto_updating or self.busy or self.running:
            return
        outdated = [r for r in self.rows if r.needs_update]
        if not outdated:
            return
        self.auto_updating = True

        def step(i: int):
            if i >= len(outdated) or self.busy or self.running:
                self.auto_updating = False
                return
            r = outdated[i]
            self.set_status(f"Updating {r.name} automatically…")
            self.port_list.select_row(r.row)
            GLib.timeout_add(150, lambda: (self.install(lambda: step(i + 1)), False)[1])
        step(0)

    def _update_summary(self) -> None:
        if self.ports_checking:
            return
        parts = []
        if self.ports_checked > 0:
            if self.ports_outdated > 0:
                parts.append(f"{self.ports_outdated} of {self.ports_checked} installed ports need an update")
            elif self.ports_unknown > 0:
                parts.append(f"{self.ports_checked - self.ports_unknown} ports up to date, "
                             f"{self.ports_unknown} could not be checked")
            else:
                parts.append(f"all {self.ports_checked} installed ports up to date")
        if self.app_checked:
            parts.append("app update available" if self.app_outdated else "app up to date")
        if not parts:
            return
        text = " · ".join(parts) + " · checked just now"
        self.set_status(text[0].upper() + text[1:])

    def _check_app_update(self, on_done: Optional[Callable[[], None]] = None) -> None:
        if self.app_release is not None:
            self.app_checked = self.app_outdated = True
            self._update_summary()
            if on_done:
                on_done()
            return

        task = activity.start("Checking for app update", "Looking for the latest release…")

        def done(release):
            self.app_checked = True
            activity.complete(task, "ViceLauncher is up to date" if release is None
                              else f"ViceLauncher {release.tag} is available")
            if release is None:
                self.app_outdated = False
                debug_log.write("updates", "app: up to date")
            else:
                self.app_outdated = True
                self.app_release = release
                debug_log.write("updates", f"app: {release.tag} available")
                self.app_update_button.set_label("Update · " + release.tag)
                self.app_update_button.set_visible(True)
                if self.settings.auto_update_app:
                    if app_updater.can_self_update():
                        upd = activity.start("Updating ViceLauncher", f"Installing {release.tag}…")

                        def appimage_done(result):
                            ok = isinstance(result, tuple) and len(result) == 2 and result[0]
                            if ok:
                                activity.complete(upd, f"Installed ViceLauncher {release.tag}")
                            else:
                                activity.fail(upd, result[1] if isinstance(result, tuple) and len(result) > 1
                                              else "update failed")
                            self._appimage_updated(result, release)

                        background(lambda: app_updater.install_appimage(release), appimage_done)
                    else:
                        self.notifier = self.notifier or Notifier()
                        self.notifier.notify("ViceLauncher " + release.tag, "A new release is available. "
                                             + app_updater.update_hint())
            self._update_summary()
            if on_done:
                on_done()

        def failed(_ex):
            self.app_checked = True
            activity.fail(task, "Could not check for app updates")
            debug_log.write("updates", "app: could not check")
            self._update_summary()
            if on_done:
                on_done()
        background(app_updater.latest, done, failed)

    def _appimage_updated(self, result, release: Optional[app_updater.AppRelease] = None) -> None:
        ok, message = result if isinstance(result, tuple) and len(result) == 2 else (False, "update failed")
        self.notifier = self.notifier or Notifier()
        if ok:
            self.app_outdated = False
            self.app_update_button.set_visible(False)
            # The new version shows these notes on its first start: that is the one popup an
            # automatic update gets.
            if release is not None:
                pending_notes.save(release)
            self.notifier.notify("ViceLauncher updated", message[0].upper() + message[1:])
            self.set_status("App update installed; it takes effect next time you open the launcher.")
            self._update_summary()
        else:
            self.notifier.notify("ViceLauncher update failed", message)

    def _app_update_clicked(self) -> None:
        if self.app_release is None:
            return
        AppUpdateWindow(self, self.app_release).present()

    def show_pending_notes(self) -> None:
        """After an automatic update, the notes of the release this version replaced."""
        notes = pending_notes.take()
        if notes is None:
            return
        self._notes_shown = True
        WhatsNewWindow(self, notes).present()

    def show_startup_notices(self) -> None:
        self.show_pending_notes()
        self.maybe_appimage_notice()

    def maybe_appimage_notice(self) -> None:
        """One quick note for AppImage users: 2.3.0 can update the file for them."""
        if os.environ.get("VICELAUNCHER_SMOKE_SECONDS"):
            return
        if app_updater.install_kind() != "appimage":
            return
        if (self.settings.appimage_notice_version or "") == VERSION:
            return
        # The what's-new popup after an automatic update already says what changed.
        if getattr(self, "_notes_shown", False):
            return
        self.settings.appimage_notice_version = VERSION
        port_store.save_settings(self.settings)
        if self.settings.auto_update_app:
            detail = ("In ViceLauncher 2.3.0, this AppImage updates itself: each new version is "
                      "downloaded, checked against its SHA-256 and installed for you. You can turn "
                      "that off in Settings > Updates.")
        elif not app_updater.can_self_update():
            detail = ("ViceLauncher 2.3.0 can update this AppImage for you, but this copy sits in a "
                      "folder it cannot write to. Move it somewhere you can write, then turn on "
                      "\"Install ViceLauncher updates automatically\" in Settings > Updates.")
        else:
            detail = ("In ViceLauncher 2.3.0, this AppImage can update itself: turn on "
                      "\"Install ViceLauncher updates automatically\" in Settings > Updates, and each "
                      "new version is downloaded, checked against its SHA-256 and installed for you. "
                      "The update button still does it by hand whenever you prefer.")
        inform(self, "Automatic AppImage updates", detail)

    def _save_install_log(self, effort: Effort) -> None:
        try:
            d = paths.logs_dir(self.settings, effort.id)
            os.makedirs(d, exist_ok=True)
            with open(os.path.join(d, f"install-{_dt.datetime.now():%Y%m%d-%H%M%S}.log"), "w", encoding="utf-8") as f:
                f.write("\n".join(self.log) + "\n")
        except OSError:
            pass

    # ---------------------------------------------------------------------------------- uninstall

    def _uninstall_clicked(self) -> None:
        effort = self.effort
        if effort is None:
            return
        if self.busy or self.running:
            self.set_status("Stop the port first, then uninstall it.")
            return

        def answer(ok: bool):
            if not ok:
                return
            d = paths.port_dir(self.settings, effort.id)
            compat = paths.compat_dir(self.settings, effort.id)
            task = activity.start("Uninstalling " + effort.name, "Counting files…")
            self.busy = True
            self.uninstalling_id = effort.id
            r = self._row_for_id(effort.id)
            self._update_actions()
            if r is not None:
                r.set_install_progress(True, 0.0, "Counting files…")
            self._show_uninstall_progress(effort, "Counting files…", None)
            protons = self.protons

            def report(detail: str, percent: Optional[float]) -> None:
                activity.update(task, detail, percent)

                def show():
                    if r is not None:
                        r.set_install_progress(True, (percent or 0.0) / 100.0, detail)
                    self._show_uninstall_progress(effort, detail, percent)
                ui(show)

            def work():
                # A Wine server still holding the prefix would recreate files while we delete them.
                if os.path.isdir(os.path.join(compat, "pfx")):
                    best = proton.pick_proton(self.settings, protons or [])
                    if best is not None and best.wineserver:
                        plan = proton.LaunchPlan([], dict(os.environ), True, best, compat, best.wineserver, "proton")
                        proton.kill_wineserver(plan)

                def on_progress(done: int, total: int) -> None:
                    if total > 0:
                        report(f"Removing files — {done} of {total}", min(100.0, done * 100.0 / total))
                    else:
                        report("Counting files…", None)

                if os.path.lexists(d):
                    fs_util.delete_tree(d, progress=on_progress)
                return not os.path.exists(d)

            def cleanup() -> None:
                self.busy = False
                self.uninstalling_id = None
                if r is not None:
                    r.set_install_progress(False, 0.0)
                self._hide_uninstall_progress(effort)
                self._update_actions()

            def done(gone: bool):
                activity.complete(task, "Removed " + effort.name)
                cleanup()
                self._after_uninstall(effort, d, gone)

            def failed(ex):
                activity.fail(task, str(ex))
                cleanup()
                debug_log.write("error", f"uninstall: {ex}")
                self._after_uninstall(effort, d, not os.path.exists(d))
                inform(self, "Could not remove it", str(ex))
            background(work, done, failed)

        confirm(self, f"Remove {effort.name} from this PC?",
                "This permanently deletes its workspace (the port's files, its downloaded release, its Proton "
                "prefix and its saves). Once removed it is gone forever and cannot be recovered. Your GTA VI "
                "folder is never touched.", "Uninstall", answer)

    def _show_uninstall_progress(self, effort: Effort, detail: str, percent: Optional[float]) -> None:
        if self.effort is None or self.effort.id != effort.id:
            return
        if self.bar is not None:
            self.bar.set_visible(True)
            if percent is None:
                self.bar.set_indeterminate(True)
            else:
                self.bar.set_indeterminate(False)
                self.bar.set_value(percent)
        if self.phase_text is not None:
            self.phase_text.remove_css_class("danger-text")
            self.phase_text.set_text(detail)
            self.phase_text.set_visible(True)

    def _hide_uninstall_progress(self, effort: Effort) -> None:
        if self.effort is None or self.effort.id != effort.id:
            return
        if self.bar is not None:
            self.bar.set_indeterminate(False)
            self.bar.set_visible(False)
        if self.phase_text is not None:
            self.phase_text.set_visible(False)

    def _after_uninstall(self, effort: Effort, d: str, gone: bool) -> None:
        if self._is_current(effort):
            self.state = PortState()
        r = next((x for x in self.rows if x.effort.id == effort.id), None)
        if r is not None:
            r.update(PortState())
            r.set_unknown()
        self.port_sizes.pop(effort.id, None)
        self._load_port_sizes()
        self.log, self.log_chars = [], 0
        self.log_visible = False
        debug_log.write("app", f"uninstall {effort.id} · {d} removed={gone}")
        self.set_status(f"{effort.name} uninstalled — its folder, links, prefix and downloads are gone." if gone else
                        f"{effort.name} is partly removed — some files in {d} were in use.")
        if self._is_current(effort):
            self.build_detail()

    # ---------------------------------------------------------------------------------- launch

    def stop_current_process(self) -> None:
        if self.run_cancel is not None:
            self.run_cancel.cancel()

    def _wrong_vendor(self, effort: Effort) -> bool:
        """A build whose GPU list does not include this PC's card."""
        return score.wrong_vendor(effort, self.rig)

    def _launch_no_mods(self) -> None:
        if self.running or self.busy or self.state is None or not self.state.can_launch:
            return
        self.launch(no_mods=True)

    def launch(self, no_mods: bool = False) -> None:
        effort, recipe, state = self.effort, self.recipe, self.state
        if effort is None or recipe is None:
            return
        if looks_private(effort.name):
            self.set_status("This build is private: there is nothing to install or launch.")
            return
        # A vendor-only build on the other card fails deep inside the port ("Wine exited with code
        # 5"), which reads as a launcher fault. Ask first, once, instead (#184).
        if not getattr(self, "_vendor_override", False) and self._wrong_vendor(effort):
            def answer(yes: bool) -> None:
                if not yes:
                    return
                self._vendor_override = True
                try:
                    self.launch(no_mods=no_mods)
                finally:
                    self._vendor_override = False

            confirm(self, f"{effort.name} is built for {'/'.join(effort.gpu)}.",
                    f"Your {self.rig.gpu_vendor} card is not what this build targets, so it may not start. "
                    "If another build for your card is listed, use that one.",
                    "Launch anyway", answer)
            return
        exe = install_engine.resolve_path(self.settings, effort.id, recipe.run.exe)
        if not exe or not os.path.isfile(exe):
            exe = state.exe
        if not exe or not os.path.isfile(exe):
            found = self._find_port_executable(effort)
            if found is not None:
                exe = found
                self.append_log(f"Auto-fix: the recipe path was missing, using {os.path.basename(found)} from the "
                                "port folder.")
        if not exe or not os.path.isfile(exe):
            self.set_status("No executable for this port yet. Install it first.")
            return

        work = (install_engine.resolve_path(self.settings, effort.id, recipe.run.working_dir) or state.work_dir
                or paths.port_dir(self.settings, effort.id))
        mode = self._runtime_mode()
        use_proton = proton.needs_proton(exe, mode)
        game_dir = paths.game_dir(self.settings, effort.id)
        game_exe = install_engine.find_game_exe(game_dir, exclude=exe)
        # If the user added a missing file (such as game_scarlett_master.exe) to their game folder
        # after installing this port, link any newly added files into the workspace before launching.
        if (game_exe is None and self.settings.game_folder
                and os.path.isdir(self.settings.game_folder)
                and os.path.isdir(game_dir)):
            try:
                res = hardlinker.link(self.settings.game_folder, game_dir, recipe.writable)
                if res.linked + res.symlinked + res.copied > 0:
                    self.append_log(
                        f"Synced {count_text(res.linked + res.symlinked + res.copied, 'newly added game file')} into workspace.")
                    state.snapshot = hardlinker.snapshot(self.settings.game_folder)
                    port_store.save_state(self.settings, effort.id, state)
                    game_exe = install_engine.find_game_exe(game_dir, exclude=exe)
            except Exception as ex:
                self.append_log("Could not sync new game files: " + str(ex))
        if (effort.id or "").lower() == "pengvin" and os.path.isdir(game_dir):
            try:
                if game_exe is None and self.settings.game_folder:
                    real = install_engine.find_real_game_exe(self.settings.game_folder, min_bytes=0)
                    if real:
                        install_engine.link_game_exe_into(game_dir, real, self.append_log)
                install_engine.ensure_pengvin_game_names(game_dir, self.append_log)
                game_exe = install_engine.find_game_exe(game_dir, exclude=exe)
            except OSError as ex:
                self.append_log("Could not prepare PengVIn's game folder names: " + str(ex))
            if game_exe is None:
                msg = (f"No game_scarlett_master.exe was found in {self.settings.game_folder or game_dir} or beside it. "
                       "Put the game's executable (about 115 MB) in the game folder, then press Launch again.")
                self.set_status("GAME EXECUTABLE MISSING")
                self.append_log("Cannot launch: " + msg)
                inform(self, "Game executable missing", msg)
                return
        if game_exe is None:
            game_exe = install_engine.launch_game_exe(self.settings, effort.id, exclude=exe)
        if game_exe and install_engine.pe_is_64bit(game_exe) is False:
            real = install_engine.find_real_game_exe(self.settings.game_folder)
            if real:
                self.append_log(f"Auto-fix: {os.path.basename(game_exe)} in the chosen folder is a 32-bit "
                                f"installer or repack shortcut, so this run uses the 64-bit game at {real}.")
                game_exe = real
            else:
                msg = (f"{os.path.basename(game_exe)} in the chosen game folder is a 32-bit program "
                       "(an installer or repack shortcut), but the ports only load the 64-bit game. "
                       "Choose the folder that holds the real game_scarlett_master.exe (about 115 MB).")
                self.set_status(msg)
                self.append_log("Cannot launch: " + msg)
                return
        mapper = proton.to_wine_path if use_proton else None
        try:
            argv = launcher.build_argv(recipe, self.flags, game_dir, game_exe, map_path=mapper)
        except RuntimeError as ex:
            self.set_status(str(ex))
            self.append_log("Cannot launch: " + str(ex))
            return
        flag_env = launcher.build_env(self.flags)
        flag_env.update(launcher.cache_env(self.settings))
        flag_env.update(launcher.recipe_env(recipe))
        if recipe.gpu_env and (self.settings.gpu_adapter or "").strip():
            flag_env[recipe.gpu_env] = self.settings.gpu_adapter.strip()
        if no_mods:
            # The larp core's own switch: the port starts with its mods folder ignored.
            flag_env["LARP_NO_MODS"] = "1"
        # Not every core reads that switch, so the folder itself is moved aside for this run and
        # put back when it ends. A launcher crash mid-run leaves it as mods.off.
        self._parked_mods = mods.park(self.settings, effort.id) if no_mods else None

        state.runs += 1
        state.last_run_utc = utc_iso(utc_now())
        self._note_run(effort.id)
        self.running = True
        self.launch_owner = effort
        board.set_playing(effort.id, effort.name, "/".join(effort.gpu or []),
                          state.playtime_seconds)
        cancel = self.run_cancel = CancelToken()
        if self.settings.minimise_on_launch:
            self.minimize()
            self._auto_minimised = True
        if self.settings.show_console:
            if self.console is not None:
                self.console.close_without_prompt()
            self.console = ConsoleWindow(self.get_application(), effort.name, self.rig.vram_gb, self.rig.ram_gb,
                                         self.stop_current_process, gpu_name=self.rig.gpu_name,
                                         cpu_name=self.rig.cpu, build=state.installed_ref or state.phase)
            self.console.set_visible(True)
        self._update_actions()
        self._set_launch_status("Starting…")
        settings, protons, stdin = self.settings, self.protons, recipe.run.stdin
        port_dir = paths.port_dir(settings, effort.id)

        def plan_for(target: str, args: List[str],
                     proton_override: Optional[proton.ProtonInstall] = None) -> proton.LaunchPlan:
            if use_proton:
                mount_folder = settings.game_folder
                if game_exe and not paths.is_inside(game_exe, game_dir):
                    mount_folder = os.path.dirname(game_exe)
                return proton.build_proton_command(
                    target, args, settings=settings, port_dir=port_dir, workdir=work,
                    game_folder=mount_folder, workspace_root=paths.workspace(settings), flag_env=flag_env,
                    protons=protons, nvidia=(self.rig.gpu_vendor == "NVIDIA") or None,
                    proton_override=proton_override)
            env = dict(os.environ)
            env.update(flag_env)
            # A native port may still call wine for one helper; SteamOS/Bazzite have Proton's.
            env["PATH"] = proton.native_tool_path(protons, env.get("PATH"))
            return proton.LaunchPlan([target, *args], env, False)

        def run_once(plan: proton.LaunchPlan) -> LaunchAttempt:
            for n in plan.notes:
                self.enqueue(n)
            if plan.setup_argv:
                self.enqueue(f"Preparing the Proton prefix with {plan.proton.name} (once per Proton version)…")
                code = launcher.run(plan.setup_argv, work, plan.env, lambda l: self.enqueue(l, True), cancel)
                if code != 0 and plan.compatdata:
                    # A prefix half-made by another Proton cannot be upgraded: Proton stops while
                    # copying its DLLs into system32 (#191). Saves live outside the prefix for every
                    # port that has one, so building it again from empty is safe.
                    pfx = os.path.join(plan.compatdata, "pfx")
                    if os.path.isdir(pfx):
                        self.enqueue("The Proton prefix could not be upgraded; resetting it and trying once more…",
                                     True)
                        fs_util.delete_tree(pfx)
                        code = launcher.run(plan.setup_argv, work, plan.env,
                                            lambda l: self.enqueue(l, True), cancel)
                if code != 0:
                    # Leave nothing half-made for the next attempt, and let the caller try another Proton.
                    if plan.proton is not None and plan.compatdata:
                        pfx = os.path.join(plan.compatdata, "pfx")
                        if os.path.isdir(pfx):
                            fs_util.delete_tree(pfx)
                    name = plan.proton.name if plan.proton is not None else "Proton"
                    raise proton.PrefixSetupError(name, code)
                if not proton.mark_prefix_ready(plan) and plan.classic_argv:
                    self.enqueue("Could not read Proton's DLL overrides; launching through steam.exe this time "
                                 "(the port's own output is not shown).")
                    plan.argv = plan.classic_argv
            if plan.uses_proton and plan.compatdata:
                proton.ensure_dxc_in_prefix(plan.compatdata, log=lambda l: self.enqueue(l, True))
            # One save folder for every port: the previous port's saves have to be here before
            # the game starts, not only when the Saves window opens.
            saves.pull_shared(settings, effort.id, recipe, lambda l: self.enqueue(l, True))
            self.enqueue(f"> [{plan.label}] " + launcher.display(plan.target_argv))
            runner = launcher.Runner(plan.argv, work, plan.env, stdin)
            cancel.throw_if_cancelled()
            runner.start()
            nonlocal session_started
            session_started = time.monotonic()
            self.current_runner, self.current_plan = runner, plan
            if self._session is not None:
                self._session.attach(runner.proc.pid if runner.proc else None)
            cancel.on_cancel(lambda: runner.stop(after=lambda: proton.kill_wineserver(plan)))
            output: collections.deque = collections.deque(maxlen=4000)
            started = time.monotonic()
            watch = threading.Thread(target=self._watch_process, args=(runner, output, effort, plan), daemon=True)
            watch.start()

            def on_line(line: str):
                output.append(line)
                if self._session is not None:
                    self._session.line(line)
                self.enqueue(line, True)
            code = runner.wait(on_line)
            if cancel.cancelled:
                raise OperationCancelled()
            return LaunchAttempt(code, time.monotonic() - started, "\n".join(output))

        def run_with_fallback(target: str, args_list: List[str]) -> LaunchAttempt:
            """Start through the chosen Proton; if its own files cannot make a prefix, try the next (#277)."""
            candidates = proton.candidate_protons(settings, protons) if use_proton else []
            if len(candidates) <= 1:
                return run_once(plan_for(target, args_list))
            tried: List[str] = []
            for candidate in candidates:
                plan = plan_for(target, args_list, proton_override=candidate)
                tried.append(candidate.name)
                try:
                    return run_once(plan)
                except proton.PrefixSetupError as ex:
                    self.enqueue(f"{candidate.name} could not make the prefix; trying the next Proton instead.",
                                 True)
                    debug_log.write("launch", f"prefix setup failed with {candidate.name}: {ex}")
            raise RuntimeError("No installed Proton could create the prefix (tried " + ", ".join(tried) + "). "
                               "Verify them in Steam (Library > Proton) or pick another one in "
                               "Settings > Proton & compatibility. See the log.")

        def work_fn() -> LaunchAttempt:
            if getattr(recipe, "linux_compiler", False):
                ui(self._set_launch_status, "Checking the shader compiler…")
                install_engine.ensure_linux_d3dcompiler(
                    paths.app_dir(settings, effort.id), lambda line: self.enqueue(line, True), cancel)
            if (effort.id or "").lower() == "pengvin":
                ui(self._set_launch_status, "Preparing PengVIn…")
                install_engine.ensure_pengvin_runtime(
                    recipe, exe, work, lambda line: self.enqueue(line, True), cancel)
            attempt = run_with_fallback(exe, argv)
            # A fast failure with a command-line complaint: these packages often ship a launcher and a
            # separate engine binary. Retry once against the engine, which is what runs a title.
            if attempt.exit_code != 0 and attempt.elapsed < 25:
                retry = self._find_engine_fallback(effort, attempt.output, exe, game_exe, mapper)
                if retry is not None:
                    self.enqueue("Auto-fix: that command was rejected, so this build runs its engine directly. "
                                 f"Starting {os.path.basename(retry[0])} run …")
                    attempt = run_with_fallback(retry[0], retry[1])
            if (attempt.exit_code != 0 and attempt.elapsed < 25 and game_exe is not None
                    and "beside this program" in attempt.output.lower()):
                self.enqueue("Auto-fix: this build needs the game executable as an argument. Retrying with it.")
                attempt = run_with_fallback(exe, ["play", mapper(game_exe) if mapper else game_exe])
            return attempt

        def done(attempt: LaunchAttempt):
            self._flush_queue()
            state.phase = "Stopped"
            state.playtime_seconds += int(max(0.0, attempt.elapsed))
            board.report_playtime(self.settings, effort.id, effort.name, "/".join(effort.gpu or []),
                                  state.playtime_seconds, int(max(0.0, attempt.elapsed)))
            try:
                if attempt.exit_code == 0:
                    self._set_launch_status("Closed")
                else:
                    failure = failure_classifier.classify(attempt.exit_code, attempt.output, wine=use_proton)
                    reason = failure.reason[:1].upper() + failure.reason[1:]
                    self._set_launch_status(f"Exited after {attempt.elapsed:.0f}s (code {attempt.exit_code})"
                                            if failure.offer_issue else reason)
                    self._explain_failure(attempt.output)
                    if failure.offer_issue:
                        last = next((l.strip() for l in reversed(failure_classifier.strip(attempt.output).split("\n"))
                                     if l.strip()), "no output")
                        self._offer_issue("Launch failed", effort, f"Exit code {attempt.exit_code}: {last}")
                    else:
                        self._show_port_failure(effort, attempt, failure)
                if self.console is not None:
                    self.console.mark_finished(attempt.exit_code)
            except Exception as ex:  # noqa: BLE001 - a console error must never keep the launcher running
                self.append_log("Could not close the console cleanly: " + str(ex))
            finally:
                try:
                    self._backup_after_play(effort, recipe)
                finally:
                    self._launch_finished(effort, state, attempt)
                    self._finish_session(attempt.exit_code)

        def stopped() -> None:
            self._flush_queue()
            self.append_log("Stopped.")
            state.phase = "Stopped"
            ran = int(max(0.0, time.monotonic() - (session_started or launched_at)))
            state.playtime_seconds += ran
            board.report_playtime(self.settings, effort.id, effort.name, "/".join(effort.gpu or []),
                                  state.playtime_seconds, ran)
            try:
                if self.console is not None:
                    self.console.mark_stopped()
                self._set_launch_status("Stopped")
            except Exception as ex:  # noqa: BLE001 - cleanup still has to release the port
                self.append_log("Could not finish the stopped status: " + str(ex))
            finally:
                try:
                    self._backup_after_play(effort, recipe)
                finally:
                    self._launch_finished(effort, state, None)
                    self._finish_session(-1)

        def failed(ex: BaseException):
            self._flush_queue()
            if isinstance(ex, OperationCancelled):
                stopped()
                return
            self.append_log("Could not start: " + str(ex))
            self.log_visible = True
            self._refresh_log_box()
            self.set_status("Launch failed: " + str(ex))
            self._explain_failure(str(ex))
            try:
                if self.console is not None:
                    self.console.mark_finished(-1)
                if "no proton was found" in str(ex).lower():
                    inform(self, "Proton is needed", str(ex))
                else:
                    self._offer_issue("Launch failed", effort, str(ex))
            except Exception as ui_ex:  # noqa: BLE001 - a dialog must never keep the launcher running
                self.append_log("Could not finish the launch failure status: " + str(ui_ex))
            finally:
                self._launch_finished(effort, state, None)
                self._finish_session(-1)

        launched_at = time.monotonic()
        # Always running while a port runs, so the console's frame-rate card has a source. The
        # report is written in finish() only when session reports are on.
        try:
            self._session = session_reports.SessionRecorder(
                self.settings, effort, state.installed_ref or state.phase, self.rig)
        except Exception as ex:  # noqa: BLE001 - a report must never block a launch
            debug_log.write("sessions", f"recorder: {ex}")
            self._session = None
        if self.console is not None and self._session is not None:
            self.console.attach_recorder(self._session)
        if self.settings.auto_save_backups and self.settings.auto_save_before:
            try:
                item = save_manager.backup(self.settings, effort.id, recipe, "before play",
                                           self.settings.auto_save_keep)
                if item is not None:
                    self.append_log(f"Save backup kept before play: {item.size_text}.")
            except Exception as ex:  # noqa: BLE001
                self.append_log("Could not back up the saves: " + str(ex))
        session_started: Optional[float] = None
        background(work_fn, done, failed)

    def _watch_process(self, runner: launcher.Runner, output, effort: Effort, plan: proton.LaunchPlan) -> None:
        """Wayland has no window titles to watch: 'still alive' means running; a silent prompt is reported."""
        warned = False
        for i in range(300):
            time.sleep(1)
            if runner.proc is None or runner.proc.poll() is not None:
                return
            if i == 2:
                ui(self._set_launch_status, "Running · " + plan.label)
            if not warned and i >= 30:
                warned = True
                tail = "\n".join(list(output)[-12:])
                if QUESTION_RX.search(tail):
                    self.enqueue("This build is asking a question. The launcher already closed its input, so it is "
                                 "using the default answer.")
                    self.enqueue('If it stays here, add a "stdin" answer to the recipe for this port.')
                    self.enqueue("Log: " + paths.logs_dir(self.settings, effort.id))

    def _backup_after_play(self, effort: Effort, recipe: Recipe) -> None:
        if not (self.settings.auto_save_backups and self.settings.auto_save_after):
            return
        try:
            item = save_manager.backup(self.settings, effort.id, recipe, "after play",
                                       self.settings.auto_save_keep)
            if item is not None:
                self.append_log(f"Save backup kept after play: {item.size_text}.")
        except Exception as ex:  # noqa: BLE001
            self.append_log("Could not back up the saves: " + str(ex))

    def _launch_finished(self, effort: Effort, state: PortState, attempt: Optional[LaunchAttempt]) -> None:
        mods.unpark(getattr(self, "_parked_mods", None))
        self._parked_mods = None
        plan_label = self.current_plan.label if self.current_plan is not None else "native"
        # The port has written its saves by now: put them in the one folder every port shares.
        try:
            shared_recipe = self.recipe if self.effort is effort else recipe_store.load(effort.id)
        except Exception:  # noqa: BLE001 - a port without a recipe has nothing to share
            shared_recipe = None
        saves.push_shared(self.settings, effort.id, shared_recipe, lambda l: self.append_log(l))
        self.running = False
        board.set_playing(None)
        self.launch_owner = None
        self.current_runner = None
        self.current_plan = None
        self.run_cancel = None
        changed = install_engine.verify_game_folder(state)
        if changed:
            self.append_log(f"WARNING: {count_text(len(changed), 'game file')} changed since the last check: "
                            + ", ".join(changed[:3]))
            self.set_status(f"{count_text(len(changed), 'game file')} changed - the port wrote through a link.")
            if state.game_root:
                state.snapshot = hardlinker.snapshot(state.game_root)
        if attempt is not None and attempt.exit_code != 0:
            self.log_visible = True
            history.record(effort.id, effort.name, "Launch failed", attempt.output[-400:])
        self._save_launch_log(effort)
        if attempt is not None:
            written = reports.write_run(self.settings, effort, recipe_store.load(effort.id), attempt.exit_code,
                                        attempt.elapsed, attempt.output, plan_label)
            if written:
                self.append_log("Run report: " + written)
        port_store.save_state(self.settings, effort.id, state)
        if self._is_current(effort):
            self.state = state
            if self.row is not None:
                self.row.update(state)
            self._update_actions()
            self._update_runtime_badge()
            self._refresh_log_box()
            self._refresh_play()

        if attempt is not None and star.due(attempt.elapsed, self.settings.star_asked):
            self._ask_for_star()
        if (attempt is not None and attempt.elapsed >= 60 and state.runs > 2
                and not state.review_asked and self.settings.share_data is True):
            state.review_asked = True
            port_store.save_state(self.settings, effort.id, state)
            self._ask_for_review(effort, state)

    def _ask_for_review(self, effort: Effort, state: PortState) -> None:
        """After the third run of a port, ask once whether to review it; a review is public, so
        only when sharing is on, the same rule the review button follows."""
        def answer(yes: bool) -> None:
            if not yes:
                return
            from .review_dialog import ReviewDialog
            ReviewDialog(self.get_application(), self.settings, effort.id, effort.name,
                         state.installed_ref, lambda _ok: self.build_detail()).present()

        confirm(self, f"You have run {effort.name} {state.runs} times.",
                "Want to say how it ran? A review is one per port per day, and it shows the machine it ran on.",
                "Review it", answer)

    def _ask_for_star(self) -> None:
        self.settings.star_asked = True
        port_store.save_settings(self.settings)
        confirm(self,
                "If ViceLauncher has done well for you, a star on GitHub helps other people find it.",
                "Open the repository and leave one?",
                "Open GitHub",
                lambda yes: open_uri(self, star.URL) if yes else None)

    def _find_port_executable(self, effort: Effort) -> Optional[str]:
        port = paths.port_dir(self.settings, effort.id)
        if not os.path.isdir(port):
            return None
        noise = ("unins", "vcredist", "vc_redist", "unitycrash", "crashreport", "dxsetup", "dotnet")

        def guess(name: str) -> int:
            n = name.lower()
            s = 0
            if "engine" in n:
                s += 4
            if "play" in n:
                s += 3
            if "victory" in n or "kelvar" in n or "dexnom" in n:
                s += 2
            if n in ("kelvaroq.exe", "setup.exe"):
                s -= 3
            return s
        found = []
        for root, dirs, files in os.walk(port):
            dirs[:] = [d for d in dirs if d not in ("game", "compatdata", ".git", "archive")]
            for f in files:
                if f.lower().endswith(".exe") and not any(x in f.lower() for x in noise):
                    p = os.path.join(root, f)
                    try:
                        found.append((guess(f), os.path.getsize(p), p))
                    except OSError:
                        pass
        return max(found)[2] if found else None

    def _find_engine_fallback(self, effort: Effort, log: str, current: str, game_exe: Optional[str], mapper):
        low = log.lower()
        if not ("unrecognized subcommand" in low or "usage:" in low or "unknown command" in low):
            return None
        if game_exe is None:
            return None
        arg = mapper(game_exe) if mapper else game_exe
        app = paths.app_dir(self.settings, effort.id)
        if os.path.isdir(app):
            for root, _dirs, files in os.walk(app):
                for f in files:
                    fl = f.lower()
                    if "engine" in fl and fl.endswith(".exe") and "desktop" not in fl:
                        return os.path.join(root, f), ["run", arg, "--execute"]
        # No separate engine: this binary is the engine, it just has no play subcommand.
        return current, ["run", arg, "--execute"]

    def _explain_failure(self, text: str) -> None:
        low = text.lower()
        if "vcruntime140" in low or "msvcp140" in low or "0xc000007b" in low:
            self.append_log("Fix: run the port with a current Proton (Settings → Proton & compatibility); Proton "
                            "bundles the Visual C++ runtime. Proton Experimental has the newest one.")
        if "not on path" in low or ("cargo" in low and "not found" in low) or "rust" in low and "installed" in low:
            self.append_log("Fix: install Rust with rustup (https://rustup.rs), then press Retry install.")
        if "mingw" in low and "missing" in low:
            self.append_log("Fix: install the MinGW cross-compiler named above, then press Retry install.")
        if "no such file" in low and "game_scarlett_master" in low:
            self.append_log("Fix: the folder in Settings does not hold the game executable. Point it at the folder "
                            "that does.")
        if "has no game_scarlett_master" in low:
            self.append_log("Fix: put game_scarlett_master.exe in the game folder chosen in Settings, then launch again.")
        if "storage" in low and "denied" in low:
            self.append_log(f"Fix: a port could not write its cache. Check that {paths.local_root()} is writable.")
        if "vk_error" in low or "vkcreateinstance" in low or "no adapters found" in low:
            self.append_log("Fix: Proton needs Vulkan. Install your GPU's Vulkan driver and check `vulkaninfo "
                            "--summary`.")

    def _show_install_failure(self, effort: Effort, message: str, failure) -> None:
        """An install failure that names its own cause: no launcher issue is offered."""
        body = (f"Install failed for {effort.name} ({effort.repo}).\n\n{failure.reason}.\n\n"
                f"{failure.explanation}\n\n{failure.advice}\n\n"
                f"Error:\n{failure_classifier.strip(message)}")
        try:
            ErrorReportWindow(self, f"Install failed for {effort.name}", body,
                              failure.explanation + " " + failure.advice, offer_issue=False,
                              external_url=_repo_web(effort.repo) or None,
                              header=("This is the project, not the launcher" if failure.kind == "Port"
                                      else "This is the machine or the network, not the launcher"),
                              settings=self.settings, effort=effort).present()
        except Exception as ex:  # noqa: BLE001
            self.set_status(failure.reason + ".")
            self.append_log("Could not show the failure details: " + str(ex))

    def _show_port_failure(self, effort: Effort, attempt: LaunchAttempt, failure) -> None:
        code = attempt.exit_code & 0xFFFFFFFF
        body = (f"Launch failed for {effort.name} ({effort.repo}).\n"
                f"Exit code {attempt.exit_code} (0x{code:08X}) — {failure.reason}.\n"
                f"Ran for {attempt.elapsed:.0f} seconds.\n\n{failure.explanation}\n\n{failure.advice}\n\n"
                f"Last output, colour codes removed:\n{failure_classifier.tail(attempt.output)}\n")
        try:
            ErrorReportWindow(self, f"Launch failed for {effort.name}", body, failure.explanation + " " + failure.advice,
                              offer_issue=False,
                              external_url=_repo_web(effort.repo) or None,
                              header=("This is the port, not the launcher" if failure.kind == "Port"
                                      else "A dependency is missing, not a launcher bug"),
                              settings=self.settings, effort=effort,
                              port_report_url=error_reporter.port_crash_url(
                                  effort, attempt.exit_code, attempt.output, self.settings, self.rig)).present()
        except Exception as ex:  # noqa: BLE001
            self.set_status(failure.reason + ".")
            self.append_log("Could not show the failure details: " + str(ex))

    def _offer_issue(self, stage: str, effort: Effort, error: str) -> None:
        try:
            t = error_reporter.title(stage, effort.name)
            b = error_reporter.body(stage, effort, error, self._log_tail(40), self.settings, self.rig)
            earlier = history.earlier(effort.id, error)
            if earlier is not None:
                when = str(earlier.get("utc") or "")[:19].replace("T", " ")
                b = f"This port failed the same way before, on {when} (launcher history).\n\n" + b
            ErrorReportWindow(self, t, b, f"{stage} for {effort.name}. A prefilled report is ready — nothing is sent "
                                          "until you submit it on GitHub.", settings=self.settings,
                              effort=effort).present()
        except Exception as ex:  # noqa: BLE001
            self.set_status("Could not prepare the report: " + str(ex))

    def _log_tail(self, n: int) -> str:
        return "\n".join(self.log[-n:]).rstrip()

    def _save_launch_log(self, effort: Effort) -> None:
        try:
            d = paths.logs_dir(self.settings, effort.id)
            os.makedirs(d, exist_ok=True)
            path = os.path.join(d, f"launch-{_dt.datetime.now():%Y%m%d-%H%M%S}.log")
            with open(path, "w", encoding="utf-8") as f:
                f.write("\n".join(self.log) + "\n")
            self.append_log("Log saved: " + path)
        except OSError:
            pass

    def _set_launch_status(self, text: str) -> None:
        if self.launch_owner is not None and not self._is_current(self.launch_owner):
            return
        self.set_status(text)
        if self.phase_text is not None:
            self.phase_text.set_text(text)
            self.phase_text.set_visible(True)
            self.phase_text.remove_css_class("danger-text")
        if self.bar is not None:
            self.bar.set_visible(False)

    def _update_actions(self) -> None:
        if self.primary is None:
            return
        if self.effort is not None and looks_private(self.effort.name):
            self.primary.set_label("Private build")
            self.primary.set_sensitive(False)
            self.primary.set_tooltip_text(
                "The author has not published this build, so there is nothing to install or launch.")
            if self.no_mods_button is not None:
                self.primary_row.show_item(self.no_mods_button, False)
            self.primary_row.show_item(self.cancel_button, False)
            return
        if self.no_mods_button is not None:
            self.primary_row.show_item(self.no_mods_button, False)
        this_uninstalling = (self.uninstalling_id is not None and self.effort is not None
                             and self.uninstalling_id == self.effort.id)
        this_busy = self.busy and self.effort is not None and self.installing_id == self.effort.id
        self.primary.set_sensitive(True)
        self.primary_row.show_item(self.cancel_button, this_busy and not this_uninstalling)
        if self.install_all_button is not None:
            self.install_all_button.set_sensitive(not self.busy and not self.running)
        if self.update_all_button is not None:
            self.update_all_button.set_sensitive(not self.busy and not self.running)
        if self.prep_button is not None:
            self.secondary_row.show_item(
                self.prep_button,
                self._can_prepare() and not self.busy and not self.running and self.prep is None)
        if self.uninstall_button is not None and self.effort is not None:
            self.secondary_row.show_item(
                self.uninstall_button, port_store.port_exists(self.settings, self.effort.id))
            self.uninstall_button.set_sensitive(not self.busy and not self.running)
        if self.mods_button is not None and self.effort is not None:
            # A mod's page belongs to a port that is here: nothing can be installed into a missing one.
            self.primary_row.show_item(
                self.mods_button, port_store.port_exists(self.settings, self.effort.id))
            self.mods_button.set_sensitive(not self.busy and not self.running)
        if this_uninstalling:
            self.primary.set_label("Uninstalling…")
            self.primary.set_sensitive(False)
            return
        if this_busy:
            self.primary.set_label("Working…")
            self.primary.set_sensitive(False)
            return
        if self.busy:
            self.primary.set_label("Removing…" if self.uninstalling_id is not None else "Installing…")
            self.primary.set_sensitive(False)
            return
        if self.running:
            self.primary.set_label("Stop")
            return
        # A different release is picked in the version card: Launch becomes Update, and pressing it
        # installs that release rather than starting the one that is already there.
        installed = (self.state.installed_ref or "") if self.state is not None else ""
        pinned = self._pinned_tag()
        if ((self.state.can_launch or self.state.is_ready)
                and pinned and pinned.lower() != installed.lower()):
            self.primary.set_label("Update")
            self.primary.set_tooltip_text(f"Install {pinned}")
            return
        if self.state.can_launch or self.state.is_ready:
            count = (mods.count_for_port(self.effort.id)
                     if self.effort is not None and port_store.port_exists(self.settings, self.effort.id)
                     else 0)
            self.primary.set_label("Launch" + (f" ({count} mod{'s' if count != 1 else ''})" if count else ""))
            # Always here beside Launch: the folder is parked for the run, whatever the core reads.
            if self.no_mods_button is not None:
                self.primary_row.show_item(self.no_mods_button, True)
            return
        if (self.effort is not None and not port_store.port_exists(self.settings, self.effort.id)
                and (self.recipe is None or (self.recipe.source.type or "") == "manual"
                     or not recipe_store.has_recipe(self.effort.id))):
            has_repo = bool((self.effort.repo or "").strip() or (self.recipe.homepage if self.recipe else ""))
            if not has_repo:
                self.primary.set_label("Not supported yet")
                self.primary.set_sensitive(False)
                self.primary.set_tooltip_text(
                    "PortWatch lists this build, but it has no public repository or install recipe yet.")
                return
            self.primary.set_label("Open repository")
            self.primary.set_sensitive(True)
            self.primary.set_tooltip_text(
                "This port has no automatic install: build it with the project's own steps.")
            return
        if (self.effort is not None and self.effort.repo_gone
                and not port_store.port_exists(self.settings, self.effort.id)):
            self.primary.set_label("NUKED")
            self.primary.set_sensitive(False)
            self.primary.set_tooltip_text(
                "The repository is gone. Change the repository link in Tools, or wait for an update.")
            return
        if (self.effort is not None and self.effort.platform == "linux"
                and sys.platform.startswith("win")
                and not port_store.port_exists(self.settings, self.effort.id)):
            self.primary.set_label("Linux only")
            self.primary.set_sensitive(False)
            self.primary.set_tooltip_text("This is a native Linux build; install it on a Linux machine.")
            return
        if not self.settings.game_folder:
            self.primary.set_label("Install")
            self.primary.set_sensitive(False)
            return
        if self.state.phase in ("Failed", "Cancelled"):
            self.primary.set_label("Retry install")
        else:
            self.primary.set_label("Install" if recipe_store.has_recipe(self.effort.id) else "Install anyway")

    def _update_progress(self, p: Optional[InstallProgress]) -> None:
        if self.bar is None or self.phase_text is None:
            return
        self.phase_text.remove_css_class("danger-text")
        if p is None:
            if self.state.phase in ("Failed", "Cancelled"):
                self.bar.set_visible(True)
                self.bar.set_value(0)
                self.phase_text.set_text(self.state.last_error or "")
                self.phase_text.set_visible(True)
                self.phase_text.add_css_class("danger-text")
            else:
                self.bar.set_visible(False)
                self.phase_text.set_text("")
                self.phase_text.set_visible(False)
            return
        self.bar.set_visible(True)
        if p.percent is None and p.phase not in ("Failed", "Cancelled"):
            self.bar.set_indeterminate(True)
        else:
            self.bar.set_value(p.percent or 0)
        self.phase_text.set_text(p.detail)
        self.phase_text.set_visible(True)
        if p.phase in ("Failed", "Cancelled"):
            self.phase_text.add_css_class("danger-text")

    # ================================================================================== settings

    def _suggest_clicked(self) -> None:
        try:
            self._open_suggest()
        except Exception as ex:  # noqa: BLE001
            self.set_status("Could not open the suggestion window: " + str(ex))

    def _open_suggest(self) -> None:
        """Collect a title and a description, then open GitHub's issue form prefilled as a suggestion."""
        from .. import VERSION
        from ..services import suggestions, system_info

        win = Gtk.Window(title="Suggest something")
        style_window(win)
        win.set_transient_for(self)
        win.set_application(self.get_application())
        win.set_modal(True)
        win.set_default_size(620, 500)

        root = margins(box(True, 0), 20, 24, 18, 24)
        win.set_child(root)
        root.append(label("SUGGEST SOMETHING", "h-big"))
        root.append(margins(label(
            "A feature, a fix, or a port you want on the board. GitHub opens in your browser with the "
            "title and text filled in and the suggestion tag applied, so you can still edit it before "
            "submitting.", "meta", wrap=True), top=6, bottom=14))

        root.append(field_label("TITLE"))
        title_entry = Gtk.Entry()
        root.append(title_entry)

        root.append(margins(field_label("WHAT SHOULD IT BE"), top=14))
        body_view = text_view("notes", wrap=True)
        body_scroll = scrolled(body_view)
        body_scroll.set_vexpand(True)
        body_scroll.add_css_class("logframe")
        root.append(body_scroll)

        status = margins(label("", "meta", "small", wrap=True), top=8)
        root.append(status)

        row = margins(box(False, 8), top=12)
        row.set_halign(Gtk.Align.END)
        row.append(button("Cancel", "ghost", win.close))
        send_button = PrimaryButton("Open on GitHub", None)
        row.append(send_button.widget)
        root.append(row)

        def send() -> None:
            buffer = body_view.get_buffer()
            body = buffer.get_text(buffer.get_start_iter(), buffer.get_end_iter(), False).strip()
            title = (title_entry.get_text() or "").strip()
            if not title:
                status.set_text("Give it a title first.")
                title_entry.grab_focus()
                return
            if not body:
                status.set_text("Add a sentence or two about what it should do.")
                return
            open_uri(win, suggestions.url(title, body, VERSION, system_info.os_name()))
            status.set_text("Opened in your browser with the suggestion tag. Edit it there, then press Submit.")
            send_button.set_sensitive(False)

        send_button.button.connect("clicked", lambda _b: send())
        win.present()

    def _settings_clicked(self) -> None:
        try:
            dlg = SettingsWindow(self, self.settings, self.rig, self.scan, self._apply_game_folder,
                                 self._apply_ports_folder, self.protons)

            def theme_changed(name: str):
                theme.install_name(name)
                self._apply_decorations()
                if self.effort is not None:
                    self.build_detail()

            def protons_changed(found):
                self.protons = found
                self._update_runtime_badge()
            dlg.theme_changed = theme_changed
            dlg.protons_changed = protons_changed
            dlg.check_now = lambda finished: self.load_ports(True, True, finished)
            dlg.ports_changed = lambda: self.load_ports(True, False)
            dlg.changed = self._settings_changed
            dlg.deck_changed = self._apply_deck_layout
            dlg.mcp_changed = self._apply_mcp
            dlg.mcp_running = lambda: bool(self._mcp_server and self._mcp_server.running)
            dlg.refresh_mcp_status()

            def closed(*_):
                port_store.save_settings(self.settings)
                self._apply_check_timer()
                self._update_check_text()
                if self.effort is not None and not self.busy:
                    self.build_detail()
                for r in self.rows:
                    r.refresh()
                return False
            dlg.connect("close-request", closed)
            dlg.present()
        except Exception as ex:  # noqa: BLE001
            self.set_status("Settings failed: " + str(ex))
            debug_log.write("error", "settings: " + repr(ex))

    def _apply_game_folder(self, folder: str) -> None:
        if not folder:
            return
        if not os.path.isdir(folder):
            self.set_status("That folder does not exist.")
            return
        full = os.path.abspath(folder)
        if full == "/" or paths.mount_root(full) == full:
            inform(self, "Pick the game's folder, not a whole drive",
                   "Pick the folder that holds the game files, not the root of a drive — the ports folder has to sit "
                   "beside it on the same filesystem.")
            return
        self.settings.game_folder = folder
        self.settings.workspace_root = None
        port_store.save_settings(self.settings)
        self.set_status(f"Scanning {folder}…")

        def done(scan):
            self.scan = scan
            self.set_status("Game folder: found " + scan.summary if scan.looks_like_game
                            else "No GTA VI files found in that folder.")
            # Every stored state holds absolute paths from the old folder: an install no longer matches.
            for r in self.rows:
                st = port_store.load_state(self.settings, r.effort.id)
                if st.game_root != folder:
                    st.phase, st.last_error, st.exe, st.work_dir, st.game_root = "NotInstalled", None, None, None, None
                    st.snapshot = []
                    if port_store.port_exists(self.settings, r.effort.id):
                        port_store.save_state(self.settings, r.effort.id, st)
                r.update(st)
            if self.effort is not None:
                self.state = port_store.load_state(self.settings, self.effort.id)
                self.build_detail()
        background(lambda: system_info.scan(folder), done)

    def _apply_ports_folder(self, folder: str) -> None:
        if not folder or not os.path.isdir(folder):
            return
        if self.settings.game_folder and not paths.same_filesystem(self.settings.game_folder, folder):
            inform(self, "That folder is on another filesystem",
                   "The ports folder has to be on the game's filesystem, because port files are hardlinked to it.")
            return
        if self.settings.game_folder and paths.is_inside(folder, self.settings.game_folder):
            inform(self, "That folder is inside your game folder", "Choose a folder beside the game instead.")
            return
        if self.settings.game_folder and paths.is_inside(self.settings.game_folder, folder):
            inform(self, "That folder contains your game folder", "Choose a folder beside the game instead.")
            return
        self.settings.workspace_root = folder
        port_store.save_settings(self.settings)
        self.set_status("Ports folder set · " + folder)
        for r in self.rows:
            r.update(port_store.load_state(self.settings, r.effort.id))
        if self.effort is not None:
            self.state = port_store.load_state(self.settings, self.effort.id)
            if self.recipe is not None:
                self._refresh_state_paths(self.effort, self.recipe, self.state)
            self.build_detail()
        self.check_port_updates()

    # ================================================================================== logging

    def enqueue(self, line: str, console: bool = False) -> None:
        """Thread-safe: a line for the log (and the console), flushed on the main loop every 120 ms."""
        with self._queue_lock:
            self._queue.append((line, console))

    def _flush_queue(self):
        with self._queue_lock:
            items, self._queue = self._queue, []
        for line, to_console in items:
            self.append_log(line)
            if to_console and self.console is not None:
                self.console.append(line)
        if self._log_dirty:
            self._log_dirty = False
            self._refresh_log_box()
        return True

    def append_log(self, line: str) -> None:
        text = line[:400]
        debug_log.write("launcher", text)
        self.log.append(text)
        self.log_chars += len(text) + 1
        if self.log_chars > 200_000:
            while self.log and self.log_chars > 150_000:
                self.log_chars -= len(self.log.pop(0)) + 1
        if self.log_visible:
            self._log_dirty = True
        else:
            if self.log_toggle is not None:
                self.log_toggle.set_sensitive(True)
            if self.copy_log_button is not None:
                self.copy_log_button.set_sensitive(True)

    def _toggle_log(self) -> None:
        self.log_visible = not self.log_visible
        self._refresh_log_box()

    def _refresh_log_box(self) -> None:
        has = bool(self.log)
        if self.log_toggle is not None:
            self.log_toggle.set_sensitive(has)
            self.log_toggle.set_label("Hide log" if self.log_visible else "Log")
        if self.copy_log_button is not None:
            self.copy_log_button.set_sensitive(has)
        if self.log_view is None or self.log_scroll is None:
            return
        show = has and self.log_visible
        self.log_scroll.set_visible(show)
        if not show:
            return
        buf = self.log_view.get_buffer()
        buf.set_text("\n".join(self.log))
        adj = self.log_scroll.get_vadjustment()
        GLib.idle_add(lambda: (adj.set_value(adj.get_upper()), False)[1])

    # ================================================================================== closing

    def _apply_mcp(self) -> bool:
        """Start, restart or stop the local MCP server to match the settings switch."""
        settings = self.settings
        if getattr(settings, "mcp_enabled", False):
            from ..services.mcp_server import McpServer
            port = int(getattr(settings, "mcp_port", 8765) or 8765)
            if port < 1024 or port > 65535:
                port = 8765
            if self._mcp_server is None:
                self._mcp_server = McpServer(self, port)
            else:
                self._mcp_server.port = port
            ok = self._mcp_server.start()
            debug_log.write("mcp", f"listening on {self._mcp_server.url}" if ok
                            else f"could not start on {self._mcp_server.url}: {self._mcp_server.last_error}")
        else:
            if self._mcp_server is not None:
                self._mcp_server.stop()
                self._mcp_server = None
            ok = False
        sw = getattr(self, "settings_window", None)
        if sw is not None and hasattr(sw, "refresh_mcp_status"):
            sw.refresh_mcp_status()
        return ok

    def mcp_call_tool(self, name: str, args: dict) -> str:
        """Called from the MCP HTTP thread; runs the tool on the GTK main thread."""
        result: dict = {}
        done = threading.Event()

        def run():
            try:
                from ..services import mcp_tools
                result["text"] = mcp_tools.call_tool(self, name, args if isinstance(args, dict) else {})
            except BaseException as ex:  # noqa: BLE001 - the tool error becomes isError
                result["error"] = ex
            finally:
                done.set()
            return False

        GLib.idle_add(run)
        if not done.wait(30):
            raise TimeoutError("The launcher UI did not answer within 30 seconds.")
        if "error" in result:
            raise result["error"]
        return result.get("text", "")

    def _on_close(self, *_):
        if self._mcp_server is not None:
            self._mcp_server.stop()
            self._mcp_server = None
        if getattr(self, "_pad", None) is not None:
            self._pad.stop()
        debug_log.write("app", f"closing · busy={self.busy} running={self.running} "
                               f"port={self.effort.id if self.effort else 'none'}")
        if self.console is not None:
            self.console.close_without_prompt()
        runner, plan = self.current_runner, self.current_plan
        if runner is not None and runner.proc is not None and runner.proc.poll() is None:
            launcher.kill_tree(runner.proc)
            if plan is not None:
                proton.kill_wineserver(plan)
        if self.busy and self.uninstalling_id is None:
            if self.install_cancel is not None:
                self.install_cancel.cancel()
            if self.installing_id is not None:
                st = port_store.load_state(self.settings, self.installing_id)
                st.phase, st.last_error = "Failed", "interrupted"
                # The link may be half done; a retry has to relink rather than trust the old snapshot.
                st.snapshot = []
                port_store.save_state(self.settings, self.installing_id, st)
        if self._check_timer:
            GLib.source_remove(self._check_timer)
            self._check_timer = 0
        activity.unsubscribe(self._activity_changed)
        if self._activity_timer:
            GLib.source_remove(self._activity_timer)
            self._activity_timer = 0
        # Remember where the grip was left, so the split survives a restart.
        if getattr(self, "paned", None) is not None:
            self.settings.table_height = self.paned.get_position()
            port_store.save_settings(self.settings)
        return False
