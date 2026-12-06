"""SettingsWindow: appearance, Proton & compatibility, folders, updates, launch, notifications, logs, this PC."""

from __future__ import annotations

import os
from typing import Callable, List, Optional

from gi.repository import Gtk

from .. import REPO_ROOT, VERSION
from ..model import GameFolderScan, Rig, Settings, ago, parse_utc
from ..services import debug_log, paths, port_store, proton, steam_deck
from .widgets import (PrimaryButton, background, box, button, check, divider, fit_to_screen, label, margins, open_uri, pick_folder, scrolled, segmented, style_window)

INTERVALS = (("Never", 0), ("15 min", 15), ("30 min", 30), ("1 h", 60), ("3 h", 180), ("6 h", 360))


class SettingsWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, rig: Rig, scan: Optional[GameFolderScan],
                 set_game_folder: Callable[[str], None], set_ports_folder: Callable[[str], None],
                 protons: Optional[List[proton.ProtonInstall]] = None) -> None:
        super().__init__(title="Settings")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 600, 780)
        self.settings = settings
        self.rig = rig
        self.scan = scan
        self._set_game = set_game_folder
        self._set_ports = set_ports_folder
        self.theme_changed: Optional[Callable[[str], None]] = None
        self.check_now: Optional[Callable[[Callable[[], None]], None]] = None
        self.protons_changed: Optional[Callable[[list], None]] = None
        self.changed: Optional[Callable[[], None]] = None
        self.sources_changed: Optional[Callable[[], None]] = None
        self.deck_changed: Optional[Callable[[bool], None]] = None
        self.protons = protons
        self._ready = False

        outer = box(True)
        self.set_child(outer)
        content = margins(box(True, 0), 20, 26, 20, 26)
        sw = scrolled(content)
        sw.set_vexpand(True)
        outer.append(sw)

        def section(title: str):
            content.append(margins(label(title, "h2"), top=4, bottom=10))

        def gap():
            content.append(margins(divider(), top=18, bottom=18))

        def note(text: str):
            content.append(margins(label(text, "meta", "small", wrap=True), left=24, top=2, bottom=10))

        def save():
            if self._ready:
                port_store.save_settings(self.settings)
                if self.changed is not None:
                    self.changed()

        # appearance
        section("APPEARANCE")
        choices = ("Dark", "Light", "System")
        current = {"light": 1, "system": 2}.get(settings.theme.lower(), 0)
        content.append(segmented(choices, current, self._theme))
        gap()

        # where it opens
        section("OPENS ON")
        content.append(segmented(("Play", "Ports"), 0 if (settings.start_tab or "play") != "ports" else 1,
                                 self._start_tab))
        note("Play opens with the last port or a recommendation. Ports opens on the list.")
        gap()

        # proton
        section("PROTON & COMPATIBILITY")
        content.append(label("Windows ports run through Proton in their own prefix (compatdata) inside the port folder.",
                             "meta", wrap=True))
        prow = box(False, 8)
        margins(prow, top=10)
        self.proton_model = Gtk.StringList()
        self.proton_drop = Gtk.DropDown(model=self.proton_model)
        self.proton_drop.set_hexpand(True)
        self.proton_drop.connect("notify::selected", self._proton_selected)
        prow.append(self.proton_drop)
        prow.append(button("Rescan", "secondary", self._rescan))
        content.append(prow)
        self.proton_info = margins(label("Looking for Proton…", "meta", "small", wrap=True), top=6, bottom=10)
        content.append(self.proton_info)
        self._proton_paths: List[str] = []

        def toggle(attr):
            def cb(on):
                setattr(self.settings, attr, on)
                save()
                self._update_proton_info()
            return cb
        content.append(check("Run Proton inside the Steam Linux Runtime container", settings.proton_use_slr,
                             toggle("proton_use_slr")))
        note("Recommended. Matches how Steam runs Proton; turn off only if the container fails to start.")
        content.append(check("Enable NVAPI (DLSS) on NVIDIA cards", settings.proton_enable_nvapi,
                             toggle("proton_enable_nvapi")))
        note("Sets PROTON_ENABLE_NVAPI=1 so ports can use DLSS and other NVIDIA features.")
        content.append(check("Show the port's output in the console", settings.proton_capture_output,
                             toggle("proton_capture_output")))
        note("Prepares the prefix the way Steam does, then runs the port with `proton runinprefix` so its output "
             "reaches the console and logs. Turn off to launch exactly like Steam (output is then hidden).")
        content.append(margins(label("EXTRA PROTON ENVIRONMENT", "field"), top=4))
        self.env_entry = Gtk.Entry()
        self.env_entry.set_placeholder_text("DXVK_HUD=fps PROTON_LOG=1")
        self.env_entry.set_text(settings.proton_extra_env or "")

        def env_changed(e):
            self.settings.proton_extra_env = e.get_text()
            save()
        self.env_entry.connect("changed", env_changed)
        content.append(self.env_entry)
        note("KEY=VALUE pairs, separated by spaces; quote values with spaces. Applied to every Proton launch.")
        gap()

        # folders
        section("FOLDERS")
        content.append(label("GAME FOLDER", "field"))
        grow = box(False, 8)
        self.game_text = label("", "mono", wrap=True)
        self.game_text.set_hexpand(True)
        grow.append(self.game_text)
        grow.append(button("Change", "secondary", self._change_game))
        content.append(grow)
        self.scan_text = margins(label("", "meta", "small", wrap=True), top=4, bottom=12)
        content.append(self.scan_text)
        content.append(label("PORTS FOLDER", "field"))
        prow2 = box(False, 8)
        self.ports_text = label("", "mono", wrap=True)
        self.ports_text.set_hexpand(True)
        prow2.append(self.ports_text)
        prow2.append(button("Change", "secondary", self._change_ports))
        prow2.append(button("Open", "ghost", self._open_ports))
        content.append(prow2)
        content.append(margins(label("Ports install here. It sits on the game's filesystem, and your game files are only "
                                     "ever read.", "meta", "small", wrap=True), top=4))

        content.append(margins(label("OUTPUT FOLDER", "field"), top=14))
        orow = box(False, 8)
        self.output_text = label(settings.output_folder or paths.output_root(settings), "mono", wrap=True)
        self.output_text.set_hexpand(True)
        orow.append(self.output_text)
        orow.append(button("Change", "secondary", self._change_output))
        orow.append(button("Default", "ghost", self._default_output))
        orow.append(button("Open", "ghost", lambda: open_uri(self, paths.output_root(self.settings))))
        content.append(orow)
        content.append(margins(label("Run reports, save exports, shared saves and diagnostics go here.",
                                     "meta", "small", wrap=True), top=4))
        gap()

        # updates
        section("UPDATES")
        content.append(label("CHECK FOR UPDATES", "field"))
        active = next((i for i, (_l, m) in enumerate(INTERVALS) if m == settings.check_interval_minutes), 3)
        content.append(margins(segmented([l for l, _m in INTERVALS], active, self._interval), top=4, bottom=12))

        def flag(attr):
            def cb(on):
                setattr(self.settings, attr, on)
                save()
            return cb
        content.append(check("Check when the launcher starts", settings.check_on_start, flag("check_on_start")))
        content.append(margins(check("Share anonymous counts and reviews with the board",
                                     settings.share_data is True, self._share_changed), top=8))
        note("CPU, RAM and GPU, the port, and how it ran. No name, no account, no address — the board's "
             "privacy page lists every field.")
        content.append(margins(check("Update installed ports automatically", settings.auto_update_ports,
                                     flag("auto_update_ports")), top=8))
        content.append(margins(check("Tell me about ViceLauncher updates automatically", settings.auto_update_app,
                                     flag("auto_update_app")), top=8))
        note("On Linux the launcher never replaces itself: a newer release shows its notes and the update command.")
        crow = box(False, 10)
        self.check_button = button("Check now", "secondary", self._check_now)
        crow.append(self.check_button)
        self.last_check = label("", "meta")
        crow.append(self.last_check)
        content.append(crow)
        gap()

        # launch
        section("LAUNCH")
        content.append(check("Minimise the launcher when a port starts", settings.minimise_on_launch,
                             flag("minimise_on_launch")))
        content.append(margins(check("Show the console window while a port runs", settings.show_console,
                                     flag("show_console")), top=8))
        content.append(margins(check("One save folder for every port", settings.shared_saves,
                                     flag("shared_saves")), top=8))
        note("Off keeps each port's saves in its own folder. On, every port reads and writes the same saves "
             "under the output folder.")
        content.append(margins(label("LOG LEVEL FOR RUST PORTS", "field"), top=12))
        self.log_drop = Gtk.DropDown.new_from_strings(["Normal", "Debug", "Trace"])
        levels = {"normal": 0, "debug": 1, "trace": 2}
        self.log_drop.set_selected(levels.get((settings.log_level or "normal").lower(), 0))

        def log_changed(drop, _p):
            self.settings.log_level = ("normal", "debug", "trace")[drop.get_selected()]
            save()
        self.log_drop.connect("notify::selected", log_changed)
        content.append(self.log_drop)
        gap()

        # notifications
        section("NOTIFICATIONS")
        content.append(check("Desktop notification when a new port looks strong on this PC", settings.notify_new_ports,
                             flag("notify_new_ports")))
        note("Only for ports that fit your graphics card and run at a usable frame rate.")
        gap()

        # port sources
        section("PORT SOURCES")

        def source(attr):
            def cb(on):
                setattr(self.settings, attr, bool(on))
                save()
                if self.sources_changed is not None:
                    self.sources_changed()
            return cb

        content.append(check("Build Watch (read first)", settings.source_buildwatch,
                             source("source_buildwatch")))
        note("buildwatch.online: the source the launcher reads first, and whose numbers win.")
        content.append(check("PortWatch, for ports Build Watch does not carry", settings.source_portwatch,
                             source("source_portwatch")))
        content.append(check("Also list the top 15 ports from vi.hails.app", settings.hails_sources,
                             source("hails_sources")))
        note("Read from that site's own plain-text ladder when the launcher starts. Ports PortWatch "
             "already carries are not repeated, and the ones added this way are marked as not tested "
             "to work.")
        gap()

        # logs
        section("DEBUG LOGS")
        lrow = box(False, 8)
        self.logs_text = label(debug_log.folder(), "mono", wrap=True)
        self.logs_text.set_hexpand(True)
        lrow.append(self.logs_text)
        lrow.append(button("Open", "ghost", lambda: open_uri(self, debug_log.folder())))
        content.append(lrow)
        content.append(margins(label("One file per launch with app, system, port and error output. The last five are "
                                     "kept.", "meta", "small", wrap=True), top=4))
        gap()

        # steam deck
        section("STEAM DECK")
        content.append(label(steam_deck.describe(), "semibold", wrap=True))
        content.append(margins(label(
            "Put ViceLauncher, or an installed port, in Steam as a non-Steam game. The entry starts the "
            "launcher headless, which prepares the same Proton prefix and flags as the Play button, so "
            "Gaming Mode, Steam Input and the overlay work. Leave Steam's Force compatibility switch off "
            "for these entries: the launcher runs Proton itself.", "meta", "small", wrap=True), top=2, bottom=10))

        deck_buttons = box(False, 8)
        deck_buttons.append(button("Add launcher and installed ports", "secondary", self._deck_add))
        deck_buttons.append(button("Remove from Steam", "ghost", self._deck_remove))
        deck_buttons.append(button("Open Gaming Mode", "ghost", self._deck_open))
        content.append(deck_buttons)

        self.deck_status = margins(label("", "meta", "small", wrap=True), top=8, bottom=10)
        content.append(self.deck_status)
        content.append(margins(label(steam_deck.restart_hint(), "meta", "small", wrap=True), bottom=10))

        content.append(label("LAYOUT", "field"))
        layout = 0 if settings.deck_layout is None else (1 if settings.deck_layout else 2)
        content.append(margins(segmented(("Automatic", "Deck", "Desktop"), layout, self._deck_layout),
                               top=4, bottom=4))
        note("Deck opens maximised with larger text and buttons and one column. Automatic turns it on for a "
             "Steam Deck and leaves desktop Linux as it is.")
        gap()

        # this pc
        section("THIS PC")
        content.append(label(rig.summary, wrap=True))
        content.append(margins(label(rig.os, "meta"), top=2))
        content.append(margins(label("The fit score on each port comes from this hardware, the port's GPU target and "
                                     "its measured frame rate.", "meta", "small", wrap=True), top=6))
        content.append(margins(button("Check again", "secondary", self._fill_deps), top=10))

        gap()
        section("DEPENDENCIES")
        self.deps_box = box(True, 2)
        content.append(self.deps_box)
        content.append(margins(button("Check again", "secondary", self._fill_deps), top=8))
        content.append(margins(label(f"ViceLauncher {VERSION} (Linux) · {REPO_ROOT}", "meta", "small", wrap=True),
                               top=10))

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

    # ------------------------------------------------------------------------------ steam deck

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

    def _fill_deps(self) -> None:
        """The dependency doctor: the folders, space and build tools an install needs."""
        from ..services import setup_check
        child = self.deps_box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.deps_box.remove(child)
            child = nxt
        for ok, name, detail in setup_check.run(self.settings):
            row = box(False, 8)
            row.set_valign(Gtk.Align.START)
            row.append(label("\u2713" if ok else "\u2715", "success-text" if ok else "danger-text"))
            text = box(True, 0)
            text.append(label(name, "semibold"))
            text.append(label(detail, "meta", "small", wrap=True))
            text.set_hexpand(True)
            row.append(text)
            self.deps_box.append(row)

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
        pick_folder(self, "Select the folder that holds your GTA VI install. It is only ever read.",
                    self.settings.game_folder, picked)

    def _change_ports(self) -> None:
        def picked(folder):
            self._set_ports(folder)
            self._refresh_folders()
        pick_folder(self, "Select the folder where ports should install.", paths.workspace(self.settings), picked)

    def _open_ports(self) -> None:
        path = paths.workspace(self.settings)
        try:
            os.makedirs(path, exist_ok=True)
        except OSError:
            pass
        open_uri(self, path)

    def _change_output(self) -> None:
        def picked(folder: str) -> None:
            self.settings.output_folder = folder
            port_store.save_settings(self.settings)
            self.output_text.set_text(folder)
        pick_folder(self, "Where reports and save exports go", self.settings.output_folder, picked)

    def _default_output(self) -> None:
        self.settings.output_folder = None
        port_store.save_settings(self.settings)
        self.output_text.set_text(paths.output_root(self.settings))

    def _check_setup(self) -> None:
        """Run the setup check and show it, with the folders as they are set now."""
        from ..services import setup_check
        from .error_report_window import ErrorReportWindow

        items = setup_check.run(self.settings)
        title, body = setup_check.describe(items)
        ErrorReportWindow(self, "Setup check", body, "Checked just now, using the folders in Settings.",
                          offer_issue=False, external_url=None, header=title,
                          settings=self.settings).present()

    # ---------------------------------------------------------------------------------- misc

    def _start_tab(self, index: int) -> None:
        self.settings.start_tab = "ports" if index == 1 else "play"
        if self._ready:
            port_store.save_settings(self.settings)

    def _theme(self, index: int) -> None:
        if not self._ready:
            return
        name = ("dark", "light", "system")[index] if 0 <= index < 3 else "dark"
        self.settings.theme = name
        port_store.save_settings(self.settings)
        if self.theme_changed is not None:
            self.theme_changed(name)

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
