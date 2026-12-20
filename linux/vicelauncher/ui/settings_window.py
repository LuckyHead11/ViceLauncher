"""SettingsWindow: appearance, Proton & compatibility, folders, updates, launch, notifications, logs, this PC."""

from __future__ import annotations

import os
from typing import Callable, List, Optional

from gi.repository import GLib, Gtk

from .. import REPO_ROOT, VERSION
from ..model import GameFolderScan, Rig, Settings, ago, christmas_season_active, parse_utc
from ..services import (app_updater, debug_log, paths, port_store, proton, proxy, saves as saves_service,
                        steam_deck, system_info, toolchain)
from ..services.cancel import CancelToken
from . import theme as _theme
from .runtime_window import RuntimeWindow
from .widgets import (PrimaryButton, background, box, button, check, copy_text, fit_to_screen, inform,
                      label, margins, open_uri, pick_folder, scrolled, segmented, style_window)

INTERVALS = (("Never", 0), ("15 min", 15), ("30 min", 30), ("1 h", 60), ("3 h", 180), ("6 h", 360))


class SettingsWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, rig: Rig, scan: Optional[GameFolderScan],
                 set_game_folder: Callable[[str], None], set_ports_folder: Callable[[str], None],
                 protons: Optional[List[proton.ProtonInstall]] = None, embedded: bool = False) -> None:
        super().__init__(title="Settings")
        self._embedded = embedded
        self._host_window = parent
        if not embedded:
            style_window(self)
            self.set_transient_for(parent)
            self.set_application(parent.get_application())
            self.set_modal(True)
            fit_to_screen(self, 940, 760)
            self.set_size_request(760, 520)
        self.settings = settings
        self.rig = rig
        self.scan = scan
        self._set_game = set_game_folder
        self._set_ports = set_ports_folder
        self.theme_changed: Optional[Callable[[str], None]] = None
        self._theme_sync = False
        self._theme_options: list = []
        self.check_now: Optional[Callable[[Callable[[], None]], None]] = None
        self.protons_changed: Optional[Callable[[list], None]] = None
        self.changed: Optional[Callable[[], None]] = None
        self.ports_changed: Optional[Callable[[], None]] = None
        self.deck_changed: Optional[Callable[[bool], None]] = None
        self.mcp_changed: Optional[Callable[[], None]] = None
        self.mcp_running: Optional[Callable[[], bool]] = None
        self.protons = protons
        self._ready = False

        outer = box(True)
        self.set_child(outer)

        body = box(False, 0)
        body.set_vexpand(True)
        outer.append(body)

        # The same four sections, in the same order as the Windows settings window.
        rail = box(True, 0, "navrail")
        rail.set_size_request(182, -1)
        rail.set_hexpand(False)
        body.append(rail)
        rail.append(margins(label("SETTINGS", "colhead"), left=10, bottom=10))

        self.stack = Gtk.Stack()
        self.stack.set_hexpand(True)
        self.stack.set_vexpand(True)
        body.append(self.stack)

        nav_group = None
        for key, title in (("general", "General"), ("appearance", "Appearance"), ("updates", "Updates"),
                           ("runtime", "Runtime"), ("saves", "Saves"),
                           ("sessions", "Statistics"), ("advanced", "Advanced")):
            nav = Gtk.ToggleButton(label=title)
            nav.set_halign(Gtk.Align.FILL)
            child = nav.get_child()
            if isinstance(child, Gtk.Label):
                child.set_xalign(0)
            if nav_group is None:
                nav_group = nav
                nav.set_active(True)
            else:
                nav.set_group(nav_group)
            nav.connect("toggled", lambda b, k=key: b.get_active() and self.stack.set_visible_child_name(k))
            rail.append(nav)

        def page(key: str, title: str, blurb: str) -> Gtk.Box:
            content_box = box(True, 0)
            content_box.set_size_request(720, -1)
            content_box.set_halign(Gtk.Align.START)
            content_box.set_valign(Gtk.Align.START)
            content_box.set_hexpand(False)
            content_box.set_margin_top(20)
            content_box.set_margin_bottom(24)
            content_box.set_margin_start(26)
            content_box.set_margin_end(26)
            content_box.append(label(title, "settings-h1"))
            content_box.append(margins(label(blurb, "meta", "small", wrap=True), top=4, bottom=16))
            holder = box(True, 0)
            content_box.append(holder)
            column = box(True, 0)
            column.set_halign(Gtk.Align.FILL)
            column.set_hexpand(True)
            column.append(content_box)
            sw = scrolled(column, h=False)
            sw.set_vexpand(True)
            self.stack.add_named(sw, key)
            return holder

        def card(title: str) -> Gtk.Box:
            panel = box(True, 0, "settings-card")
            if title.strip():
                panel.append(margins(label(title, "cardtitle"), bottom=10))
            return panel

        def note(text: str) -> Gtk.Widget:
            return margins(label(text, "meta", "small", wrap=True), left=24, top=2, bottom=10)

        def save():
            if self._ready:
                port_store.save_settings(self.settings)
                if self.changed is not None:
                    self.changed()

        def flag(attr):
            def cb(on):
                setattr(self.settings, attr, on)
                save()
            return cb

        # ------------------------------------------------------------------------------ general
        general = page("general", "General", "The folders, and what happens when you press Play.")

        folders = card("Folders")
        folders.append(label("GAME FOLDER", "field"))
        grow = box(False, 8)
        self.game_text = label("", "mono", wrap=True)
        self.game_text.set_hexpand(True)
        grow.append(self.game_text)
        grow.append(button("Change", "secondary", self._change_game))
        folders.append(grow)
        self.scan_text = margins(label("", "meta", "small", wrap=True), top=4, bottom=12)
        folders.append(self.scan_text)
        folders.append(label("PORTS FOLDER", "field"))
        prow2 = box(False, 8)
        self.ports_text = label("", "mono", wrap=True)
        self.ports_text.set_hexpand(True)
        prow2.append(self.ports_text)
        prow2.append(button("Change", "secondary", self._change_ports))
        prow2.append(button("Open", "ghost", self._open_ports))
        folders.append(prow2)
        folders.append(margins(label("Ports install here. It sits on the game's filesystem, and your game files are only "
                                     "ever read.", "meta", "small", wrap=True), top=4, bottom=12))
        folders.append(label("OUTPUT FOLDER", "field"))
        orow = box(False, 8)
        self.output_text = label(settings.output_folder or paths.output_root(settings), "mono", wrap=True)
        self.output_text.set_hexpand(True)
        orow.append(self.output_text)
        orow.append(button("Change", "secondary", self._change_output))
        orow.append(button("Default", "ghost", self._default_output))
        orow.append(button("Open", "ghost", lambda: open_uri(self._window(), paths.output_root(self.settings))))
        folders.append(orow)
        folders.append(margins(label("Run reports, save exports, shared saves and diagnostics go here.",
                                     "meta", "small", wrap=True), top=4))
        folders.append(margins(label("CACHE FOLDER", "field"), top=12))
        crow = box(False, 8)
        self.cache_text = label(paths.cache_root(settings), "mono", wrap=True)
        self.cache_text.set_hexpand(True)
        crow.append(self.cache_text)
        crow.append(button("Change", "secondary", self._change_cache))
        crow.append(button("Default", "ghost", self._default_cache))
        crow.append(button("Open", "ghost", self._open_cache))
        folders.append(crow)
        folders.append(margins(label("Port caches — the Larp launcher's shaders, pipelines and images — go here. Empty "
                                     "keeps the default, ~/.cache/larp.", "meta", "small", wrap=True), top=4))
        general.append(margins(folders, bottom=14))

        opening = card("Opens on")
        opening.append(segmented(("Play", "Ports"), 0 if (settings.start_tab or "play") != "ports" else 1,
                               self._start_tab))
        opening.append(margins(label("Play opens with the last port or a recommendation. Ports opens on the list.",
                                   "meta", "small", wrap=True), top=10))
        general.append(margins(opening, bottom=14))

        when = card("When a port starts")
        when.append(check("Minimise the launcher when a port starts", settings.minimise_on_launch,
                          flag("minimise_on_launch")))
        when.append(check("Show the console window while a port runs", settings.show_console,
                          flag("show_console")))
        when.append(check("Notify me when a new port looks strong on this PC", settings.notify_new_ports,
                          flag("notify_new_ports")))
        when.append(note("Only for ports that fit your graphics card and run at a usable frame rate."))
        when.append(check("Keep running in the tray when I close the window", settings.keep_in_tray,
                          flag("keep_in_tray")))
        when.append(note("Updates keep checking while it is closed. Open it from the tray icon, or Exit there."))
        general.append(margins(when, bottom=14))

        privacy = card("Privacy")
        privacy.append(check("Share anonymous counts and reviews with the Vice Board", settings.share_data is True,
                             self._share_changed))
        privacy.append(note("CPU, RAM and GPU, the port, and how it ran. No name, no account, no address — the "
                            "board's privacy page lists every field."))
        general.append(privacy)

        # ------------------------------------------------------------------------------ appearance
        appearance = page("appearance", "Appearance", "Themes, motion and seasonal decorations.")

        theme_card = card("Theme")
        self.theme_dropdown = Gtk.DropDown.new_from_strings([])
        self.theme_dropdown.set_size_request(260, -1)
        self.theme_dropdown.connect("notify::selected", self._theme_selected)
        theme_card.append(self.theme_dropdown)
        theme_card.append(margins(label("Dark, Light and System follow the desktop; five extra palettes are "
                                        "built in: Nord, Tokyo Night, Catppuccin Mocha, Gruvbox Dark and "
                                        "Rosé Pine Dawn.", "meta", "small", wrap=True), top=10))
        self._refresh_theme_dropdown(self.settings.theme)
        appearance.append(margins(theme_card, bottom=14))

        motion_card = card("Motion")
        motion_card.append(check("Reduce motion", getattr(settings, "reduced_motion", False),
                                 flag("reduced_motion")))
        motion_card.append(note("Turns off tab and page transition animations."))
        appearance.append(margins(motion_card, bottom=14))

        self.festive_card = card("Winter")
        self.festive_box = box(True, 0)
        self.festive_box.append(check("Christmas decorations",
                                      getattr(settings, "christmas_decorations", True),
                                      flag("christmas_decorations")))
        self.festive_box.append(margins(label("Santa hat, lights and snowflakes. Automatically off from January 2; "
                                             "this setting returns on November 15.",
                                             "meta", "small", wrap=True), left=24, top=2))
        self.festive_card.append(self.festive_box)
        self.festive_card.set_visible(christmas_season_active())
        appearance.append(self.festive_card)

        # ------------------------------------------------------------------------------ updates
        updates = page("updates", "Updates", "When the launcher looks for newer builds, and whether it installs them.")

        upd = card("")
        upd.append(label("CHECK FOR UPDATES", "field"))
        active = next((i for i, (_l, m) in enumerate(INTERVALS) if m == settings.check_interval_minutes), 3)
        upd.append(margins(segmented([l for l, _m in INTERVALS], active, self._interval), top=4, bottom=12))
        upd.append(check("Check when the launcher starts", settings.check_on_start,
                         flag("check_on_start")))
        upd.append(check("Update installed ports automatically", settings.auto_update_ports,
                         flag("auto_update_ports")))
        self_install = app_updater.can_self_update()
        kind = app_updater.install_kind()
        upd.append(check("Install ViceLauncher updates automatically" if self_install
                         else "Tell me about ViceLauncher updates automatically",
                         settings.auto_update_app, flag("auto_update_app")))
        if self_install:
            note_text = ("An automatic app update downloads the new AppImage, checks its SHA-256 and "
                         "replaces this file; it takes effect the next time you open the launcher.")
        elif kind == "source":
            note_text = "This build updates from its source folder: a newer release shows its notes and the git command."
        elif kind == "package":
            note_text = ("This copy came from a system package: a newer release shows its notes, the download "
                         "and the package-manager command that updates it.")
        else:
            note_text = ("This copy came from an archive: a newer release shows its notes and the download that "
                         "replaces this folder.")
        upd.append(note(note_text))
        crow = box(False, 10)
        self.check_button = button("Check now", "secondary", self._check_now)
        crow.append(self.check_button)
        self.last_check = label("", "meta")
        crow.append(self.last_check)
        upd.append(margins(crow, top=4))
        updates.append(upd)

        # ------------------------------------------------------------------------------ runtime
        runtime = page("runtime", "Runtime", "This PC, the tools an install needs, and how Windows ports run.")

        pc = card("This PC")
        pc.append(label("GRAPHICS CARD", "field"))
        choices = ["Automatic"] + system_info.gpu_choices()
        gpu_pick = Gtk.DropDown.new_from_strings(choices)
        want_gpu = (getattr(settings, "gpu_adapter", None) or "").strip()
        gpu_pick.set_selected(choices.index(want_gpu) if want_gpu in choices else 0)
        gpu_pick.set_tooltip_text("The fit score is worked out for this card.")

        def gpu_changed(dropdown, _param) -> None:
            if not self._ready:
                return
            index = dropdown.get_selected()
            settings.gpu_adapter = None if index <= 0 or index >= len(choices) else choices[index]
            save()
        gpu_pick.connect("notify::selected", gpu_changed)
        pc.append(gpu_pick)
        pc.append(margins(label(rig.summary, wrap=True), top=8))
        pc.append(margins(label(rig.os, "meta"), top=2))
        pc.append(margins(label("The fit score on each port comes from this hardware, the port's GPU target and "
                                "its measured frame rate.", "meta", "small", wrap=True), top=6, bottom=10))
        runtime.append(margins(pc, bottom=14))

        deps = card("Dependencies")
        self.deps_box = box(True, 2)
        deps.append(self.deps_box)
        deps_row = box(False, 8)
        deps_row.set_margin_top(10)
        deps_row.append(button("Check again", "secondary", self._fill_deps))
        deps_row.append(button("Runtime packs", "ghost", self._open_runtime_packs,
                               tooltip="The runtimes and tools a port can ask for, in one list"))
        deps.append(deps_row)
        runtime.append(margins(deps, bottom=14))

        prot = card("Proton & compatibility")
        prot.append(label("Windows ports run through Proton in their own prefix (compatdata) inside the port folder.",
                          "meta", "small", wrap=True))
        prow = box(False, 8)
        prow.set_margin_top(10)
        self.proton_model = Gtk.StringList()
        self.proton_drop = Gtk.DropDown(model=self.proton_model)
        self.proton_drop.set_hexpand(True)
        self.proton_drop.connect("notify::selected", self._proton_selected)
        prow.append(self.proton_drop)
        prow.append(button("Rescan", "secondary", self._rescan))
        prot.append(prow)
        self.proton_info = margins(label("Looking for Proton…", "meta", "small", wrap=True), top=6, bottom=10)
        prot.append(self.proton_info)
        self._proton_paths: List[str] = []

        def toggle(attr):
            def cb(on):
                setattr(self.settings, attr, on)
                save()
                self._update_proton_info()
            return cb
        prot.append(check("Run Proton inside the Steam Linux Runtime container", settings.proton_use_slr,
                          toggle("proton_use_slr")))
        prot.append(note("Recommended. Matches how Steam runs Proton; turn off only if the container fails to start."))
        prot.append(check("Enable NVAPI (DLSS) on NVIDIA cards", settings.proton_enable_nvapi,
                          toggle("proton_enable_nvapi")))
        prot.append(note("Sets PROTON_ENABLE_NVAPI=1 so ports can use DLSS and other NVIDIA features."))
        prot.append(check("Show the port's output in the console", settings.proton_capture_output,
                          toggle("proton_capture_output")))
        prot.append(note("Prepares the prefix the way Steam does, then runs the port with `proton runinprefix` so its "
                         "output reaches the console and logs. Turn off to launch exactly like Steam (output is then "
                         "hidden)."))
        prot.append(margins(label("EXTRA PROTON ENVIRONMENT", "field"), top=4))
        self.env_entry = Gtk.Entry()
        self.env_entry.set_placeholder_text("DXVK_HUD=fps PROTON_LOG=1")
        self.env_entry.set_text(settings.proton_extra_env or "")

        def env_changed(e):
            self.settings.proton_extra_env = e.get_text()
            save()
        self.env_entry.connect("changed", env_changed)
        prot.append(self.env_entry)
        prot.append(note("KEY=VALUE pairs, separated by spaces; quote values with spaces. Applied to every Proton "
                         "launch."))
        runtime.append(margins(prot, bottom=14))

        deck = card("Steam Deck")
        deck.append(label(steam_deck.describe(), "semibold", wrap=True))
        deck.append(margins(label(
            "Put ViceLauncher, or an installed port, in Steam as a non-Steam game. The entry starts the "
            "launcher headless, which prepares the same Proton prefix and flags as the Play button, so "
            "Gaming Mode, Steam Input and the overlay work. Leave Steam's Force compatibility switch off "
            "for these entries: the launcher runs Proton itself.", "meta", "small", wrap=True), top=2, bottom=10))
        deck_buttons = box(False, 8)
        deck_buttons.append(button("Add launcher and installed ports", "secondary", self._deck_add))
        deck_buttons.append(button("Remove from Steam", "ghost", self._deck_remove))
        deck_buttons.append(button("Open Gaming Mode", "ghost", self._deck_open))
        deck.append(deck_buttons)
        self.deck_status = margins(label("", "meta", "small", wrap=True), top=8, bottom=10)
        deck.append(self.deck_status)
        deck.append(margins(label(steam_deck.restart_hint(), "meta", "small", wrap=True), bottom=10))
        deck.append(label("LAYOUT", "field"))
        layout = 0 if settings.deck_layout is None else (1 if settings.deck_layout else 2)
        deck.append(margins(segmented(("Automatic", "Deck", "Desktop"), layout, self._deck_layout),
                            top=4, bottom=4))
        deck.append(note("Deck opens maximised with larger text and buttons and one column. Automatic turns it on for "
                         "a Steam Deck and leaves desktop Linux as it is."))
        runtime.append(deck)

        # ----------------------------------------------------------------------------- saves
        saves = page("saves", "Saves", "Automatic backups of each port's save folder, kept with the launcher.")

        backup_card = card("Automatic backups")
        backup_card.append(check("Back up saves automatically", settings.auto_save_backups,
                                 flag("auto_save_backups")))
        backup_card.append(note("A zip of the port's saves folder, made without asking. It appears in "
                                "the port's save manager, where you can restore, export or delete it."))
        backup_card.append(check("Before each Play", settings.auto_save_before,
                                 flag("auto_save_before")))
        backup_card.append(note("The state you started from, so a crash or a bad save cannot lose it."))
        backup_card.append(check("After each session", settings.auto_save_after,
                                 flag("auto_save_after")))
        backup_card.append(note("Off by default, because a session that corrupts its own saves would "
                                "replace a good backup after a while."))
        backup_card.append(margins(label("KEEP THE LAST", "field"), left=24, top=6, bottom=4))
        keep_values = [3, 5, 10, 20]
        keep = Gtk.DropDown.new_from_strings([str(value) for value in keep_values])
        try:
            keep.set_selected(keep_values.index(settings.auto_save_keep))
        except ValueError:
            keep.set_selected(1)

        def keep_changed(dropdown, _param) -> None:
            try:
                self.settings.auto_save_keep = keep_values[dropdown.get_selected()]
            except (IndexError, TypeError):
                self.settings.auto_save_keep = 5
            save()

        keep.connect("notify::selected", keep_changed)
        keep_row = margins(box(False, 8), left=24, top=2)
        keep_row.append(keep)
        keep_row.append(label("backups per port", "meta", "small"))
        backup_card.append(keep_row)
        backup_card.append(margins(label(
            "Whatever the switches say, a port's saves are backed up once more automatically before "
            "that port is updated or reinstalled.", "meta", "small", wrap=True), left=24, top=10))
        saves.append(backup_card)

        # ----------------------------------------------------------------------------- sessions
        sessions = page("sessions", "Statistics",
                        "What the launcher records while a port runs, and what a shared report can carry.")

        recording = card("Recording")
        recording.append(check("Keep a report of every play session", settings.session_reports,
                               flag("session_reports")))
        recording.append(note("The average, median, 5% and 1% lows, the time in each frame-rate band, peak "
                              "memory and what the build itself reported. The first two minutes are left out "
                              "of the figures. The last 20 sessions per port stay on this PC."))
        recording.append(check("Sample CPU, RAM and VRAM during a session", settings.session_system,
                               flag("session_system")))
        recording.append(note("Every five seconds, without a package. Their peaks and the CPU average go in "
                              "the report."))
        recording.append(check("Take screenshots while a port runs", settings.session_screenshots,
                               flag("session_screenshots")))
        recording.append(note("At 960 pixels wide, kept on this PC with the report. When you share a report "
                              "you pick which of them go with it, up to five."))
        shot_row = box(False, 8)
        shot_row.set_margin_start(24)
        shot_row.append(label("One every", "meta", "small"))
        self.shot_minutes = Gtk.Entry()
        self.shot_minutes.set_width_chars(6)
        try:
            self.shot_minutes.update_property([Gtk.AccessibleProperty.LABEL],
                                              ["Screenshot interval in minutes"])
        except Exception:  # noqa: BLE001
            pass
        self.shot_minutes.set_text(f"{float(getattr(settings, 'session_shot_minutes', 12) or 12):g}")
        self.shot_minutes.set_sensitive(bool(settings.session_screenshots))
        self.shot_minutes.set_tooltip_text("How often one is taken, in minutes. 0.5 is every 30 seconds.")
        shot_row.append(self.shot_minutes)
        shot_row.append(label("minutes", "meta", "small"))
        recording.append(margins(shot_row, left=24, top=4))

        def shot_changed(_entry) -> None:
            try:
                value = float((self.shot_minutes.get_text() or "").strip().replace(",", "."))
            except ValueError:
                return
            if value <= 0:
                return
            self.settings.session_shot_minutes = min(120.0, max(0.25, value))
            save()
        self.shot_minutes.connect("changed", shot_changed)
        recording.append(margins(note(
            "Decimals work: 0.5 is every 30 seconds. At most 60 stay per session, so a very short interval "
            "stops at the sixtieth."), left=0))
        sessions.append(margins(recording, bottom=14))

        sharing = card("Sharing")
        sharing.append(label(
            "Every report has a Share button in the Statistics tab. Port reports are anonymous only: with the "
            "switch above off, Share offers to turn it on first. The share window lists the version, GPU, CPU, "
            "RAM and playtime that go with it, and lets you tick up to five of the session's screenshots. The "
            "rest stay here, and a report is only sent when you press Share.", "meta", "small", wrap=True))
        sessions.append(sharing)

        # ----------------------------------------------------------------------------- advanced
        advanced = page("advanced", "Advanced", "The switches most people never touch.")

        proxy_card = card("Network proxy")
        self.proxy_entry = Gtk.Entry()
        self.proxy_entry.set_hexpand(True)
        try:
            self.proxy_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Proxy address"])
        except Exception:  # noqa: BLE001
            pass
        self.proxy_entry.set_text(settings.proxy_url or "")
        self.proxy_entry.set_sensitive(settings.proxy_enabled)
        self.proxy_hint = label("", "meta", "small", wrap=True)

        def show_proxy_hint() -> None:
            text = self.proxy_entry.get_text().strip()
            self.proxy_hint.remove_css_class("warn-text")
            if not settings.proxy_enabled:
                self.proxy_hint.set_text("Off. The system proxy, if there is one, is used as before.")
            elif text and not proxy.is_valid(text):
                self.proxy_hint.add_css_class("warn-text")
                if text.lower().startswith("https://"):
                    self.proxy_hint.set_text("A https:// proxy address is not supported. Use "
                                             "http://host:port — that one carries HTTPS sites too.")
                else:
                    self.proxy_hint.set_text("That is not a proxy address. Use http://host:port.")
            elif not text:
                self.proxy_hint.set_text("Enter the proxy address, for example http://127.0.0.1:8080.")
            else:
                self.proxy_hint.set_text("On. The launcher and its install tools go through this proxy.")

        def proxy_changed(entry) -> None:
            if not self._ready:
                return
            text = entry.get_text().strip()
            show_proxy_hint()
            if text and not proxy.is_valid(text):
                return
            settings.proxy_url = text
            proxy.apply(settings)
            save()

        def proxy_toggled(on: bool) -> None:
            settings.proxy_enabled = on
            self.proxy_entry.set_sensitive(on)
            proxy.apply(settings)
            show_proxy_hint()
            save()

        proxy_card.append(check("Use a proxy for the launcher's HTTP and HTTPS traffic",
                                settings.proxy_enabled, proxy_toggled))
        prow = box(False, 8)
        prow.append(label("ADDRESS", "field"))
        prow.append(self.proxy_entry)
        proxy_card.append(margins(prow, top=8))
        proxy_card.append(margins(self.proxy_hint, left=24, top=6))
        proxy_card.append(margins(label(
            "Use http://host:port. One HTTP proxy carries HTTPS sites too. Credentials can be in the "
            "address: http://user:pass@host:port. Left off, the system proxy is used as before.",
            "meta", "small", wrap=True), left=24, top=6))
        self.proxy_entry.connect("changed", proxy_changed)
        show_proxy_hint()
        advanced.append(margins(proxy_card, bottom=14))

        mcp = card("MCP control (Claude, OpenCode)")
        mcp_status = label("", "meta", "small", wrap=True)
        mcp_url = label(f"http://127.0.0.1:{settings.mcp_port or 8765}/mcp", "mono", wrap=True)
        mcp_copy_button = button("Copy prompt", "secondary", lambda: None)

        def mcp_copy() -> None:
            from ..services.mcp_server import prompt
            if copy_text(self._window(), prompt(settings.mcp_port or 8765)):
                mcp_copy_button.set_label("Copied")
                GLib.timeout_add(1500, lambda: (mcp_copy_button.set_label("Copy prompt"), False)[1])

        mcp_copy_button.connect("clicked", lambda _b: mcp_copy())

        def mcp_toggled(on: bool) -> None:
            settings.mcp_enabled = on
            save()
            if self.mcp_changed is not None:
                self.mcp_changed()
            self.refresh_mcp_status()

        mcp.append(check("Allow Claude / OpenCode to control ViceLauncher over a local MCP server",
                         settings.mcp_enabled, mcp_toggled))
        mrow = box(False, 8)
        mcp_url.set_hexpand(True)
        mrow.append(mcp_url)
        mrow.append(mcp_copy_button)
        mcp.append(margins(mrow, top=8))
        mcp.append(margins(mcp_status, top=6))
        mcp.append(margins(label(
            "The server listens on 127.0.0.1 only and stops when this is switched off or the launcher "
            "closes. Copy prompt gives Claude Code and OpenCode ready-to-paste configs and explains the "
            "port, console, log, install, repair and settings tools.", "meta", "small", wrap=True), top=6))
        self.mcp_status = mcp_status
        self.mcp_url = mcp_url
        self.mcp_copy_button = mcp_copy_button
        advanced.append(margins(mcp, bottom=14))

        sources = card("Port source")
        sources.append(note("Ports come from PortWatch (portwatch-vi.xyz): its tracker and Lab data files are "
                            "read directly and refreshed automatically."))
        old_legacy = check("Show old PortWatch / legacy ports",
                           bool(getattr(settings, "legacy_ports_enabled", False)),
                           self._legacy_ports_changed)
        old_legacy.set_tooltip_text("Show old ports saved from before the PortWatch switch. Ports installed on "
                                    "this PC are always shown.")
        sources.append(old_legacy)
        sources.append(note("Old ports from before the PortWatch switch. Installed ports always stay in the "
                            "list, even with this off."))
        hide_bw = check("Remove all outdated Build Watch ports",
                        bool(getattr(settings, "hide_buildwatch_ports", False)),
                        self._hide_buildwatch_changed)
        hide_bw.set_tooltip_text("Hide every Build Watch-only port. Ports installed on this PC always stay in "
                                 "the list.")
        sources.append(hide_bw)
        sources.append(note("Hides every Build Watch-only port, including old runner entries not on PortWatch. "
                            "Installed ports always stay in the list. When PortWatch and Build Watch list the same "
                            "port, PortWatch wins."))
        advanced.append(margins(sources, bottom=14))

        logs = card("Debug logs")
        lrow = box(False, 8)
        self.logs_text = label(debug_log.folder(), "mono", wrap=True)
        self.logs_text.set_hexpand(True)
        lrow.append(self.logs_text)
        lrow.append(button("Open", "ghost", lambda: open_uri(self._window(), debug_log.folder())))
        logs.append(lrow)
        logs.append(margins(label("One file per launch with app, system, port and error output. The last five are kept.",
                                  "meta", "small", wrap=True), top=4, bottom=12))
        logs.append(label("LOG LEVEL FOR RUST PORTS", "field"))
        self.log_drop = Gtk.DropDown.new_from_strings(["Normal", "Debug", "Trace"])
        levels = {"normal": 0, "debug": 1, "trace": 2}
        self.log_drop.set_selected(levels.get((settings.log_level or "normal").lower(), 0))

        def log_changed(drop, _p):
            self.settings.log_level = ("normal", "debug", "trace")[drop.get_selected()]
            save()
        self.log_drop.connect("notify::selected", log_changed)
        logs.append(margins(self.log_drop, top=4))
        advanced.append(margins(logs, bottom=14))

        about = card("About")
        about.append(label(f"ViceLauncher {VERSION} (Linux) · {REPO_ROOT}", "meta", "small", wrap=True))
        about.append(margins(label(
            "Five tabs: Play, Ports, Mods, Statistics and Settings. The Mods tab is the built-in mod "
            "manager: browse PortWatch's catalogue, add, update, repair or remove mods per port, add "
            "your own mod file, and launch with or without mods.", "meta", "small", wrap=True), top=6))
        advanced.append(about)

        foot = box(False, 0, "footer")
        foot.set_halign(Gtk.Align.FILL)
        done = PrimaryButton("Done", self.close)
        done.widget.set_halign(Gtk.Align.END)
        done.widget.set_hexpand(True)
        foot.append(done.widget)
        outer.append(foot)

        self._refresh_folders()
        self._update_last_check()
        self._fill_protons(protons)
        self._fill_deps()
        if self._deck_enabled():
            self.add_css_class("deck")
        self._ready = True
        self.refresh_mcp_status()

    # ------------------------------------------------------------------------------ steam deck

    def _window(self) -> Gtk.Window:
        """The real window for file dialogs and links: the host when embedded as the Settings page."""
        return self._host_window if self._embedded and self._host_window is not None else self

    def refresh_mcp_status(self) -> None:
        if not hasattr(self, "mcp_status"):
            return
        port = int(getattr(self.settings, "mcp_port", 8765) or 8765)
        self.mcp_url.set_text(f"http://127.0.0.1:{port}/mcp")
        if not getattr(self.settings, "mcp_enabled", False):
            self.mcp_status.set_text("Off. Nothing is listening.")
        elif self.mcp_running is not None and self.mcp_running():
            self.mcp_status.set_text("Running on 127.0.0.1 only. Copy the prompt below into Claude or OpenCode.")
        else:
            self.mcp_status.set_text("Could not start (the port may be in use). Check the debug log.")

    def _deck_enabled(self) -> bool:
        return self.settings.deck_layout if self.settings.deck_layout is not None else steam_deck.is_deck()

    def _deck_layout(self, index: int) -> None:
        if not self._ready:
            return
        self.settings.deck_layout = None if index == 0 else index == 1
        port_store.save_settings(self.settings)
        if self._deck_enabled():
            self.add_css_class("deck")
        else:
            self.remove_css_class("deck")
        if self.deck_changed is not None:
            self.deck_changed(self._deck_enabled())

    def _deck_add(self) -> None:
        self.deck_status.set_text("Writing Steam's shortcut list…")
        ids = steam_deck.installed_ids(self.settings)
        background(lambda: steam_deck.register(self.settings, ids, include_launcher=True),
                   self.deck_status.set_text, lambda ex: self.deck_status.set_text(str(ex)))

    def _deck_remove(self) -> None:
        def work():
            return steam_deck.unregister()
        background(work, self.deck_status.set_text, lambda ex: self.deck_status.set_text(str(ex)))

    def _deck_open(self) -> None:
        if steam_deck.open_gaming_mode():
            self.deck_status.set_text("Asked Steam to open Gaming Mode.")
        else:
            self.deck_status.set_text("Could not open Gaming Mode; start Steam and choose Big Picture.")

    def _open_runtime_packs(self) -> None:
        RuntimeWindow(self._window(), self.settings, self.protons).present()

    def _fill_deps(self, *_args) -> None:
        """The dependency doctor: the folders, space and build tools an install needs."""
        from ..services import setup_check
        # Scanning Proton installs and drives can wait on a slow mount; keep the UI responsive.
        background(lambda: setup_check.run(self.settings), self._show_deps, lambda _ex: None)

    def _show_deps(self, items) -> None:
        child = self.deps_box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.deps_box.remove(child)
            child = nxt
        for ok, name, detail in items:
            row = box(False, 8)
            row.set_valign(Gtk.Align.START)
            row.append(label("\u2713" if ok else "\u2715", "success-text" if ok else "danger-text"))
            text = box(True, 0)
            text.append(label(name, "semibold"))
            text.append(label(detail, "meta", "small", wrap=True))
            text.set_hexpand(True)
            row.append(text)
            if not ok and name in ("git", "Rust", "MinGW cross-linker"):
                fix = button("Fix", "secondary")
                fix.set_valign(Gtk.Align.START)
                fix.set_size_request(56, -1)
                fix.connect("clicked", lambda _b, n=name, b=fix: self._fix_dep(b, n))
                row.append(fix)
            self.deps_box.append(row)

    def _fix_dep(self, fix_btn: Gtk.Button, name: str) -> None:
        token = CancelToken()
        fix_btn.set_sensitive(False)
        fix_btn.set_label("Working…")

        def log(_line: str) -> None:
            pass

        def work():
            if name == "git":
                return toolchain.ensure_git(log, token)
            if name == "Rust":
                return toolchain.ensure_rust(log, token)
            return toolchain.ensure_mingw(log, token)

        def done(_result) -> None:
            self._fill_deps()

        def failed(ex: Exception) -> None:
            inform(self._window(), "Could not install " + name, str(ex))
            self._fill_deps()

        background(work, done, failed)

    # ---------------------------------------------------------------------------------- proton

    def _fill_protons(self, protons: Optional[list]) -> None:
        if protons is None:
            self.proton_info.set_text("Looking for Proton…")
            background(proton.discover_protons, self._fill_protons)
            return
        self.protons = protons
        was_ready, self._ready = self._ready, False
        while self.proton_model.get_n_items():
            self.proton_model.remove(0)
        best = protons[0].name if protons else "none found"
        self.proton_model.append(f"Automatic ({best})")
        self._proton_paths = ["auto"]
        for p in protons:
            self.proton_model.append(f"{p.name} · {p.runtime_label}")
            self._proton_paths.append(p.path)
        want = (self.settings.proton_version or "auto").strip()
        index = 0
        if want.lower() != "auto":
            real = os.path.realpath(os.path.expanduser(want))
            if real in self._proton_paths:
                index = self._proton_paths.index(real)
            else:
                self.proton_model.append(f"{os.path.basename(real)} · not found")
                self._proton_paths.append(want)
                index = len(self._proton_paths) - 1
        self.proton_drop.set_selected(index)
        self._ready = was_ready
        self._update_proton_info()
        if self.protons_changed is not None:
            self.protons_changed(protons)

    def _proton_selected(self, *_):
        if not self._ready:
            return
        i = self.proton_drop.get_selected()
        if 0 <= i < len(self._proton_paths):
            self.settings.proton_version = self._proton_paths[i]
            port_store.save_settings(self.settings)
        self._update_proton_info()

    def _update_proton_info(self) -> None:
        if self.protons is None:
            return
        if not self.protons:
            self.proton_info.set_text("No Proton found. In Steam, install \"Proton Experimental\" (Library → Tools), "
                                      "or put GE-Proton in ~/.steam/root/compatibilitytools.d, then press Rescan.")
            return
        chosen = proton.pick_proton(self.settings, self.protons)
        if chosen is None:
            self.proton_info.set_text("The selected Proton is missing; Windows ports cannot start until you pick another.")
            return
        slr = chosen.runtime.entry_point if chosen.runtime and chosen.runtime.present else None
        how = ("inside " + chosen.runtime.name) if (slr and self.settings.proton_use_slr) else "without a container"
        self.proton_info.set_text(f"{chosen.name} [{chosen.version or '?'}] · runs {how} · {len(self.protons)} "
                                  f"Proton build{'s' if len(self.protons) != 1 else ''} found\n{chosen.path}")

    def _rescan(self) -> None:
        self._fill_protons(None)

    # ---------------------------------------------------------------------------------- folders

    def _refresh_folders(self) -> None:
        self.game_text.set_text(self.settings.game_folder or "not set")
        self.ports_text.set_text(paths.workspace(self.settings))
        if hasattr(self, "cache_text"):
            self.cache_text.set_text(paths.cache_root(self.settings))
        if self.scan is None:
            self.scan_text.set_text("")
        else:
            self.scan_text.set_text("found " + self.scan.summary if self.scan.looks_like_game
                                    else "no game files found in that folder")

    def _change_game(self) -> None:
        def picked(folder):
            self._set_game(folder)
            self.scan = None
            self.scan_text.set_text("Counting game files…")
            self._refresh_folders()

            def done(scan):
                self.scan = scan
                self._refresh_folders()
            from ..services import system_info
            background(lambda: system_info.scan(folder), done)
        pick_folder(self._window(), "Select the folder that holds your GTA VI install. It is only ever read.",
                    self.settings.game_folder, picked)

    def _change_ports(self) -> None:
        def picked(folder):
            self._set_ports(folder)
            self._refresh_folders()
        pick_folder(self._window(), "Select the folder where ports should install.", paths.workspace(self.settings), picked)

    def _open_ports(self) -> None:
        path = paths.workspace(self.settings)
        try:
            os.makedirs(path, exist_ok=True)
        except OSError:
            pass
        open_uri(self._window(), path)

    def _change_output(self) -> None:
        def picked(folder: str) -> None:
            old_root = paths.output_root(self.settings)
            if os.path.normcase(os.path.abspath(old_root)) != os.path.normcase(os.path.abspath(folder)):
                saves_service.migrate_shared_saves(old_root, folder)
            self.settings.output_folder = folder
            port_store.save_settings(self.settings)
            self.output_text.set_text(folder)
        pick_folder(self._window(), "Where reports and save exports go", self.settings.output_folder, picked)

    def _default_output(self) -> None:
        old_root = paths.output_root(self.settings)
        self.settings.output_folder = None
        new_root = paths.output_root(self.settings)
        saves_service.migrate_shared_saves(old_root, new_root)
        port_store.save_settings(self.settings)
        self.output_text.set_text(new_root)

    def _change_cache(self) -> None:
        def picked(folder: str) -> None:
            self.settings.cache_folder = os.path.abspath(os.path.expanduser(folder))
            port_store.save_settings(self.settings)
            self.cache_text.set_text(paths.cache_root(self.settings))
        pick_folder(self._window(), "Where the port cache should go (useful when the home drive is short on space)",
                    paths.cache_root(self.settings), picked)

    def _default_cache(self) -> None:
        self.settings.cache_folder = None
        port_store.save_settings(self.settings)
        self.cache_text.set_text(paths.default_cache_dir())

    def _open_cache(self) -> None:
        path = paths.cache_root(self.settings)
        try:
            os.makedirs(path, exist_ok=True)
        except OSError:
            pass
        open_uri(self._window(), path)

    # ---------------------------------------------------------------------------------- misc

    def _start_tab(self, index: int) -> None:
        self.settings.start_tab = "ports" if index == 1 else "play"
        if self._ready:
            port_store.save_settings(self.settings)

    def _refresh_theme_dropdown(self, selected: Optional[str] = None) -> None:
        if not hasattr(self, "theme_dropdown"):
            return
        options = list(_theme.THEME_OPTIONS)
        self._theme_options = options
        pref = selected or self.settings.theme
        ids = [p for p, _name in options]
        if pref not in ids:
            pref = "dark"
            self.settings.theme = pref
            if self._ready:
                port_store.save_settings(self.settings)
        idx = ids.index(pref)
        self._theme_sync = True
        try:
            self.theme_dropdown.set_model(Gtk.StringList.new([name for _p, name in options]))
            self.theme_dropdown.set_selected(idx)
        finally:
            self._theme_sync = False

    def _theme_selected(self, dropdown: Gtk.DropDown, _pspec) -> None:
        if self._theme_sync or not self._ready:
            return
        idx = dropdown.get_selected()
        if idx < 0 or idx >= len(self._theme_options):
            return
        pref = self._theme_options[idx][0]
        self.settings.theme = pref
        port_store.save_settings(self.settings)
        if self.theme_changed is not None:
            self.theme_changed(pref)

    def refresh_festive_season(self) -> None:
        """The Winter card and its toggle only exist during the season and disappear on January 2."""
        self.festive_card.set_visible(christmas_season_active())

    def _legacy_ports_changed(self, active: bool) -> None:
        self.settings.legacy_ports_enabled = bool(active)
        port_store.save_settings(self.settings)
        if self.ports_changed is not None:
            self.ports_changed()

    def _hide_buildwatch_changed(self, active: bool) -> None:
        self.settings.hide_buildwatch_ports = bool(active)
        port_store.save_settings(self.settings)
        if self.ports_changed is not None:
            self.ports_changed()

    def _interval(self, index: int) -> None:
        if not self._ready:
            return
        self.settings.check_interval_minutes = INTERVALS[index][1]
        port_store.save_settings(self.settings)

    def _update_last_check(self) -> None:
        last = parse_utc(self.settings.last_check_utc)
        self.last_check.set_text("never checked" if last is None else "last checked " + ago(last))

    def _share_changed(self, active: bool) -> None:
        """The Settings switch: on starts sharing at once, off stops it at the next tick."""
        from ..services import board
        self.settings.share_data = bool(active)
        if active:
            board.install_id(self.settings)
        # Always hand over this settings object: the board reads share_data on every tick, and
        # it must be reading the one the switch just changed.
        board.start(self.settings)
        port_store.save_settings(self.settings)

    def _check_now(self) -> None:
        if self.check_now is None:
            return
        self.check_button.set_sensitive(False)
        self.check_button.set_label("Checking…")

        def finished():
            self.check_button.set_label("Check now")
            self.check_button.set_sensitive(True)
            self._update_last_check()
        self.check_now(finished)
