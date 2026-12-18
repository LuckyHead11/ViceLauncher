"""FirstRunWindow: welcome, game folder, ports folder — shown once, when no game folder is set."""

from __future__ import annotations

import os
from typing import Callable, Optional

from gi.repository import GLib, Gtk

from ..model import Settings
from ..services import paths, port_store, system_info
from .widgets import (fit_to_screen, PrimaryButton, background, box, button, label, margins, pick_folder, style_window)


class FirstRunWindow(Gtk.Window):
    def __init__(self, app: Gtk.Application, settings: Settings, on_done: Optional[Callable[[bool], None]] = None):
        super().__init__(application=app, title="Set up ViceLauncher")
        style_window(self)
        fit_to_screen(self, 620, 600)
        self.settings = settings
        self._on_done = on_done
        self._finished = False
        self._step = 0
        self._game = settings.game_folder or ""
        self._ports = ""
        self._ports_edited = False
        self._scan_seq = 0
        self._scan_timer = 0

        root = margins(box(True, 0), 24, 28, 20, 28)
        self.set_child(root)
        self.step_text = label("STEP 1 OF 3", "h2")
        root.append(self.step_text)
        self.step_title = label("", "h1", wrap=True)
        root.append(margins(self.step_title, top=2))
        self.step_sub = label("", "meta", wrap=True)
        root.append(margins(self.step_sub, top=6, bottom=18))

        self.stack = Gtk.Stack()
        self.stack.set_vexpand(True)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack_scroll = Gtk.ScrolledWindow()
        self.stack_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.stack_scroll.set_vexpand(True)
        self.stack_scroll.set_child(self.stack)
        root.append(self.stack_scroll)

        # step 0: welcome
        welcome = box(True, 14)
        welcome.append(label("SET UP VICELAUNCHER", "h2"))
        welcome.append(label("ViceLauncher runs the public GTA VI port projects on your PC. It needs two folders.",
                             wrap=True))
        warning = box(True, 3, "card")
        warning.append(label("This launcher uses the internet", "semibold", "warn-text"))
        warning.append(label("It checks the port trackers for new builds and downloads a port when you press "
                             "Install, and it checks for its own updates. Your game folder is never uploaded; "
                             "anonymous counts are a separate question you can answer no to.", "meta", wrap=True))
        welcome.append(margins(warning, top=4))
        for n, title, sub in (("1", "Your GTA VI folder", "Only ever read. Nothing is written to it, ever."),
                              ("2", "A ports folder", "Where each port installs. It sits on the game's filesystem so "
                               "your game files can be linked instead of copied.")):
            row = box(False, 12)
            num = label(n, "stepnum", xalign=0.5)
            num.set_valign(Gtk.Align.START)
            row.append(num)
            col = box(True, 2)
            col.append(label(title, "semibold"))
            col.append(label(sub, "meta", wrap=True))
            row.append(col)
            welcome.append(row)
        welcome.append(label("Both can be changed later in Settings. Nothing from the game is included or downloaded. "
                             "Windows ports run through Proton, which ViceLauncher finds in your Steam install.",
                             "meta", wrap=True))
        self.stack.add_named(welcome, "0")

        # step 1: game folder
        game = box(True, 8)
        game.append(label("Point ViceLauncher at your GTA VI install.", "semibold"))
        game.append(label("The folder that holds game_scarlett_master.exe and MicrosoftGame.config.", "meta", wrap=True))
        game.append(margins(label("GAME FOLDER", "field"), top=10))
        grow = box(False, 8)
        self.game_entry = Gtk.Entry()
        self.game_entry.set_hexpand(True)
        self.game_entry.set_text(self._game)
        self.game_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Game folder"])
        self.game_entry.connect("changed", self._game_changed)
        grow.append(self.game_entry)
        grow.append(button("Find it", "secondary", self._find_game))
        grow.append(button("Browse…", "secondary", self._browse_game))
        game.append(grow)
        self.game_scan = label("", "meta", wrap=True)
        game.append(self.game_scan)
        self.stack.add_named(game, "1")

        # step 2: ports folder
        ports = box(True, 8)
        ports.append(label("Where should the ports live?", "semibold"))
        self.ports_hint = label("", "meta", wrap=True)
        ports.append(self.ports_hint)
        ports.append(margins(label("PORTS FOLDER", "field"), top=10))
        prow = box(False, 8)
        self.ports_entry = Gtk.Entry()
        self.ports_entry.set_hexpand(True)
        self.ports_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Ports folder"])
        self.ports_entry.connect("changed", self._ports_changed)
        prow.append(self.ports_entry)
        prow.append(button("Browse…", "secondary", self._browse_ports))
        ports.append(prow)
        self.ports_scan = label("", "meta", wrap=True)
        ports.append(self.ports_scan)
        self.stack.add_named(ports, "2")

        self.status = label("", "danger-text", wrap=True)
        root.append(self.status)
        nav = box(False, 8)
        nav.set_halign(Gtk.Align.END)
        margins(nav, top=14)
        self.back = button("Back", "ghost", self._back)
        nav.append(self.back)
        self.next = PrimaryButton("Continue", self._next)
        self.next.button.set_size_request(120, -1)
        nav.append(self.next.widget)
        root.append(nav)

        self.connect("close-request", self._on_close)
        self._show(0)

    # ---------------------------------------------------------------------------------- steps

    def _show(self, step: int) -> None:
        self._step = step
        self.stack.set_visible_child_name(str(step))
        self.step_text.set_text(f"STEP {step + 1} OF 3")
        self.back.set_sensitive(step > 0)
        self.next.set_label("Finish" if step == 2 else "Continue")
        self.next.set_sensitive(True)
        self.status.set_text("")
        self.step_title.set_text(("Two folders and you're set", "Where is GTA VI?", "Where should ports install?")[step])
        self.step_sub.set_text((
            "ViceLauncher installs the port projects you pick and starts them. It never touches your game files.",
            "Choose the folder that holds your own GTA VI install.",
            "Each port gets its own folder here, with your game files linked in.")[step])
        if step == 1:
            self._refresh_game()
        if step == 2:
            if not self._ports_edited or not self._ports:
                self._ports = self._suggest()
                self.ports_entry.set_text(self._ports)
                self._ports_edited = False
            self._refresh_ports()

    def _next(self) -> None:
        if self._step < 2:
            if self._step == 1 and not os.path.isdir(self._game):
                return
            self._show(self._step + 1)
            return
        self._finish()

    def _back(self) -> None:
        if self._step > 0:
            self._show(self._step - 1)

    # ---------------------------------------------------------------------------------- game folder

    def _game_changed(self, entry) -> None:
        self._game = os.path.expanduser(entry.get_text().strip())
        # Typing a path passes through "/" and "/mnt", each of which would walk a whole drive.
        if self._scan_timer:
            GLib.source_remove(self._scan_timer)
        self._scan_timer = GLib.timeout_add(450, self._debounced_scan)

    def _debounced_scan(self):
        self._scan_timer = 0
        self._refresh_game()
        return False

    def _browse_game(self) -> None:
        def picked(path):
            self._game = path
            self.game_entry.set_text(path)
        pick_folder(self, "Select the folder that holds your GTA VI install. It is only ever read.", self._game, picked)

    def _find_game(self) -> None:
        if getattr(self, "_finding", False):
            return
        self._finding = True
        self.game_scan.set_text("Looking for the game on your drives…")

        def done(folder):
            self._finding = False
            if folder:
                self._game = folder
                self.game_entry.set_text(folder)
            else:
                self.game_scan.set_text("Could not find it automatically. Use Browse. to point at the "
                                        "folder.")

        def failed(ex):
            self._finding = False
            self.game_scan.set_text("Could not search: " + str(ex))

        background(system_info.find_game_folder, done, failed)

    def _refresh_game(self) -> None:
        folder = self._game
        self._scan_seq += 1
        seq = self._scan_seq
        self.game_scan.remove_css_class("warn-text")
        self.game_scan.remove_css_class("danger-text")
        if not folder:
            self.game_scan.set_text("Pick the folder that holds GTA VI to continue.")
            self.next.set_sensitive(False)
            return
        if not os.path.isdir(folder):
            self.game_scan.set_text("That folder does not exist.")
            self.game_scan.add_css_class("danger-text")
            self.next.set_sensitive(False)
            return
        if os.path.abspath(folder) == "/" or paths.mount_root(folder) == os.path.abspath(folder) == "/":
            self.game_scan.set_text("Pick the folder that holds the game files, not the root of the system.")
            self.game_scan.add_css_class("danger-text")
            self.next.set_sensitive(False)
            return
        self.game_scan.set_text("Counting game files…")

        def done(scan):
            if seq != self._scan_seq:
                return
            if scan.looks_like_game:
                self.game_scan.set_text("Found " + scan.summary)
            else:
                self.game_scan.set_text("No GTA VI files found here. You can continue, but installs will fail until "
                                        "this is right.")
                self.game_scan.add_css_class("warn-text")
            self.next.set_sensitive(True)
        background(lambda: system_info.scan(folder), done)

    # ---------------------------------------------------------------------------------- ports folder

    def _suggest(self) -> str:
        if not self._game:
            return ""
        return paths.workspace(Settings(game_folder=self._game))

    def _ports_changed(self, entry) -> None:
        text = os.path.expanduser(entry.get_text().strip())
        if text != self._ports:
            self._ports_edited = True
        self._ports = text
        self._refresh_ports()

    def _browse_ports(self) -> None:
        def picked(path):
            self._ports = path
            self._ports_edited = True
            self.ports_entry.set_text(path)
        pick_folder(self, "Select the folder where ports should install.", self._ports or self._game, picked)

    def _refresh_ports(self) -> None:
        folder = self._ports
        mount = paths.mount_root(self._game) if self._game else None
        self.ports_hint.set_text(
            "Ports install here, on the same filesystem as the game so files can be linked instead of copied."
            if not self._game else
            f"Ports install here. It has to be on the game's filesystem ({mount or '?'}) so the game files can be "
            "linked instead of copied.")
        self.ports_scan.remove_css_class("danger-text")
        if not folder:
            self.ports_scan.set_text("")
            self.next.set_sensitive(False)
            return
        if not paths.same_filesystem(folder, self._game):
            self.ports_scan.set_text("This folder is on another filesystem. Pick one on the game's filesystem — "
                                     "hardlinks cannot cross filesystems.")
            self.ports_scan.add_css_class("danger-text")
            self.next.set_sensitive(False)
            return
        if self._game and (paths.is_inside(folder, self._game) or paths.is_inside(self._game, folder)):
            self.ports_scan.set_text("The ports folder must be beside the game, not inside it or containing it.")
            self.ports_scan.add_css_class("danger-text")
            self.next.set_sensitive(False)
            return
        if not paths.is_writable(folder):
            self.ports_scan.set_text("You cannot write to this folder. Pick one you own.")
            self.ports_scan.add_css_class("danger-text")
            self.next.set_sensitive(False)
            return
        self.ports_scan.set_text("Ready. Ports will be installed in subfolders here.")
        self.next.set_sensitive(True)

    # ---------------------------------------------------------------------------------- finish

    def _finish(self) -> None:
        try:
            os.makedirs(self._ports, exist_ok=True)
            suggested = self._suggest()
            self.settings.game_folder = self._game
            self.settings.workspace_root = None if self._ports.rstrip("/") == suggested.rstrip("/") else self._ports
            port_store.save_settings(self.settings)
            self._finished = True
            self.close()
        except OSError as ex:
            self.status.set_text("Could not save: " + str(ex))

    def _on_close(self, *_):
        if self._scan_timer:
            GLib.source_remove(self._scan_timer)
            self._scan_timer = 0
        if self._on_done is not None:
            cb, self._on_done = self._on_done, None
            finished = self._finished
            GLib.idle_add(lambda: (cb(finished), False)[1])
        return False
