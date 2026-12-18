"""One-time Build Watch shutdown migration prompt."""

from __future__ import annotations

from typing import Callable, Optional

from gi.repository import Gdk, Gtk

from .widgets import box, button, fit_to_screen, label, margins, style_window


class PortWatchMigrationWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, on_choice: Callable[[Optional[bool]], None]) -> None:
        super().__init__(title="Build Watch is shutting down")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 640, 360)
        self.set_size_request(560, 300)
        self._on_choice = on_choice
        self._answered = False

        root = margins(box(True, 14), 26, 28, 22, 28)
        self.set_child(root)
        root.append(label("Build Watch is shutting down", "h1", wrap=True))
        root.append(label(
            "Build Watch is shutting down, meaning we won't have the same ports list as we usually do. "
            "Choose how to continue.", "meta", wrap=True))
        root.append(margins(label(
            "PortWatch uses new port folders for some builds. After switching, move your saves to "
            "the new port with the Save manager.", "meta", wrap=True), top=4))

        def choice_button(text: str, css: str, on_click) -> Gtk.Button:
            btn = Gtk.Button()
            btn.add_css_class(css)
            btn.set_halign(Gtk.Align.FILL)
            btn.set_hexpand(True)
            inner = label(text, "semibold", wrap=True, selectable=False)
            inner.set_xalign(0.0)
            btn.set_child(inner)
            btn.connect("clicked", lambda _b: on_click())
            return btn

        keep_all = choice_button("Keep all of my old ports and enable PortWatch in the settings",
                                 "secondary", lambda: self._answer(True))
        root.append(margins(keep_all, top=8))
        installed = choice_button("Keep my downloaded ports, and use PortWatch now",
                                  "primary", lambda: self._answer(False))
        root.append(margins(installed, top=4))
        self._keep_all = keep_all
        self.connect("close-request", self._closed)
        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", self._key_pressed)
        self.add_controller(keys)

    def _key_pressed(self, _controller, keyval, _keycode, _state) -> bool:
        if keyval == Gdk.KEY_Escape:
            self.close()
            return True
        return False

    def _answer(self, keep_all: bool) -> None:
        if self._answered:
            return
        self._answered = True
        self.close()
        callback = self._on_choice
        self._on_choice = lambda _value: None
        callback(keep_all)

    def _closed(self, *_args):
        if not self._answered:
            self._answered = True
            callback = self._on_choice
            self._on_choice = lambda _value: None
            # Closing or Escape cancels the migration: no snapshot is saved and the prompt
            # appears again on the next start.
            callback(None)
        return False

    def present_prompt(self) -> None:
        self.present()
        self._keep_all.grab_focus()
