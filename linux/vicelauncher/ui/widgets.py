"""Small building blocks shared by every window: labels, buttons, bars, dialogs and threading."""

from __future__ import annotations

import os
import threading
import traceback
from typing import Callable, Iterable, Optional

from gi.repository import Gdk, Gio, GLib, Gtk, Pango

from .. import APP_ID, resource
from ..services import debug_log, notifier
from . import theme


# ------------------------------------------------------------------------------- threading

def ui(fn: Callable, *args) -> None:
    """Runs fn on the GTK main loop (once)."""
    def cb():
        try:
            fn(*args)
        except Exception:  # noqa: BLE001
            debug_log.write("error", traceback.format_exc())
            traceback.print_exc()
        return False
    GLib.idle_add(cb)


def background(work: Callable, done: Optional[Callable] = None, error: Optional[Callable] = None) -> threading.Thread:
    """work() on a thread; done(result) or error(exception) back on the main loop."""
    def run():
        try:
            result = work()
        except BaseException as ex:  # noqa: BLE001
            debug_log.write("error", "".join(traceback.format_exception(ex)))
            if error is not None:
                ui(error, ex)
            return
        if done is not None:
            ui(done, result)
    t = threading.Thread(target=run, daemon=True)
    t.start()
    return t


# ------------------------------------------------------------------------------- widgets

def count_text(n: int, singular: str, plural: Optional[str] = None) -> str:
    """User-facing singular/plural count: 1 file, 3 files."""
    return f"{n} {singular if n == 1 else (plural or singular + 's')}"


def label(text: str = "", *classes: str, wrap: bool = False, xalign: float = 0.0, selectable: bool = True,
          ellipsize: bool = False, max_chars: int = -1) -> Gtk.Label:
    lbl = Gtk.Label(label=text or "")
    lbl.set_xalign(xalign)
    lbl.set_yalign(0.5)
    if wrap:
        lbl.set_wrap(True)
        lbl.set_wrap_mode(Pango.WrapMode.WORD_CHAR)
        lbl.set_natural_wrap_mode(Gtk.NaturalWrapMode.WORD)
    if ellipsize:
        lbl.set_ellipsize(Pango.EllipsizeMode.END)
    if max_chars > 0:
        lbl.set_max_width_chars(max_chars)
    if selectable:
        lbl.set_selectable(True)
        # Mouse selection works without putting every paragraph in the controller/keyboard focus chain.
        lbl.set_can_focus(False)
    for c in classes:
        lbl.add_css_class(c)
    return lbl


def box(vertical: bool = True, spacing: int = 0, *classes: str) -> Gtk.Box:
    b = Gtk.Box(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL, spacing=spacing)
    for c in classes:
        b.add_css_class(c)
    return b


def margins(w: Gtk.Widget, top: int = 0, right: int = 0, bottom: int = 0, left: int = 0) -> Gtk.Widget:
    w.set_margin_top(top)
    w.set_margin_end(right)
    w.set_margin_bottom(bottom)
    w.set_margin_start(left)
    return w


def button(text: str, kind: str = "secondary", on_click: Optional[Callable] = None, tooltip: str = "") -> Gtk.Button:
    b = Gtk.Button(label=text)
    b.add_css_class(kind)
    b.set_valign(Gtk.Align.CENTER)
    b.set_cursor(Gdk.Cursor.new_from_name("pointer"))
    if on_click is not None:
        b.connect("clicked", lambda _b: on_click())
    if tooltip:
        b.set_tooltip_text(tooltip)
    return b


class WrapRow(Gtk.FlowBox):
    """A wrapping row packed from the left, without the gaps FlowBox leaves when it fills or wraps hidden items."""

    def __init__(self, spacing: int = 8) -> None:
        super().__init__()
        self.set_selection_mode(Gtk.SelectionMode.NONE)
        self.set_homogeneous(False)
        self.set_min_children_per_line(1)
        self.set_max_children_per_line(16)
        self.set_column_spacing(spacing)
        self.set_row_spacing(spacing)
        # Fill the row: FlowBox measures its height at the width it is given. Aligning it to START
        # let GTK 4.14 allocate it at one child's width while measuring for the full row, wrapping
        # every button onto its own line and overflowing over the sections below (#314).
        self.set_halign(Gtk.Align.FILL)
        self.set_hexpand(True)
        self.set_valign(Gtk.Align.START)

    def add(self, child: Gtk.Widget, visible: bool = True) -> Gtk.Widget:
        self.append(child)
        self.show_item(child, visible)
        return child

    def show_item(self, child: Optional[Gtk.Widget], visible: bool) -> None:
        if child is None:
            return
        child.set_visible(visible)
        wrapper = child.get_parent()
        if wrapper is not None:
            wrapper.set_visible(visible)


class PrimaryButton:
    """The signature button: a panel-coloured button inside a purple→magenta→gold gradient ring."""

    def __init__(self, text: str, on_click: Optional[Callable] = None, big: bool = False) -> None:
        self.ring = Gtk.Box()
        self.ring.add_css_class("primary-ring")
        if big:
            self.ring.add_css_class("big")
        self.ring.set_valign(Gtk.Align.CENTER)
        self.ring.set_halign(Gtk.Align.START)
        self.button = Gtk.Button(label=text)
        self.button.set_cursor(Gdk.Cursor.new_from_name("pointer"))
        self.ring.append(self.button)
        if on_click is not None:
            self.button.connect("clicked", lambda _b: on_click())

    @property
    def widget(self) -> Gtk.Widget:
        return self.ring

    def set_label(self, text: str) -> None:
        self.button.set_label(text)

    def get_label(self) -> str:
        return self.button.get_label() or ""

    def set_sensitive(self, on: bool) -> None:
        self.button.set_sensitive(on)
        if on:
            self.ring.remove_css_class("disabled")
        else:
            self.ring.add_css_class("disabled")

    def set_visible(self, on: bool) -> None:
        self.ring.set_visible(on)

    def set_tooltip_text(self, text: str) -> None:
        self.ring.set_tooltip_text(text)
        self.button.set_tooltip_text(text)

    def grab_focus(self) -> None:
        self.button.grab_focus()


class Bar:
    """Gradient progress bar with a smooth indeterminate (scanning) mode."""

    def __init__(self, *classes: str) -> None:
        self.widget = Gtk.ProgressBar()
        for c in classes:
            self.widget.add_css_class(c)
        self.widget.set_pulse_step(0.025)
        self._pulse_id = 0
        self.widget.connect("unrealize", lambda *_: self._stop())

    def set_indeterminate(self, on: bool) -> None:
        if on:
            if not self._pulse_id:
                # Reset only when entering the mode, never on repeated updates while scanning.
                self.widget.set_fraction(0.0)
                self._pulse_id = GLib.timeout_add(33, self._pulse)
        else:
            self._stop()

    def _pulse(self):
        self.widget.pulse()
        return True

    def _stop(self):
        if self._pulse_id:
            GLib.source_remove(self._pulse_id)
            self._pulse_id = 0

    def set_value(self, pct: float) -> None:
        self._stop()
        self.widget.set_fraction(max(0.0, min(1.0, (pct or 0) / 100.0)))

    def set_visible(self, on: bool) -> None:
        if not on:
            self._stop()
        self.widget.set_visible(on)


def chip(text: str, text_class: str = "", row: bool = True) -> Gtk.Widget:
    b = Gtk.Box()
    b.add_css_class("rowchip" if row else "chip")
    b.set_valign(Gtk.Align.CENTER)
    lbl = label(text, selectable=False)
    if text_class:
        lbl.add_css_class(text_class)
    b.append(lbl)
    return b


def divider(vertical: bool = False) -> Gtk.Widget:
    d = Gtk.Box()
    d.add_css_class("vdivider" if vertical else "divider")
    return d


def field_label(text: str) -> Gtk.Label:
    lbl = label(text, "field")
    lbl.set_margin_bottom(4)
    return lbl


def logo(size: int = 26, christmas: bool = False) -> Gtk.Widget:
    names = ("logo-christmas.png", "logo.png") if christmas else ("logo.png",)
    candidates = [resource(n) for n in names] + [resource("src", n) for n in names]
    for path in candidates:
        if os.path.isfile(path):
            try:
                img = Gtk.Image.new_from_paintable(Gdk.Texture.new_from_filename(path))
                img.set_pixel_size(size)
                return img
            except GLib.Error:
                pass
    return label("VI", "brand")


class FestiveLogo(Gtk.Overlay):
    """The header logo, switching between the official mark and its hatted Christmas edition."""

    def __init__(self, size: int = 24, festive: bool = False) -> None:
        super().__init__()
        self.set_size_request(size, size)
        self._normal = logo(size, False)
        self._festive = logo(size, True)
        for image in (self._normal, self._festive):
            image.set_halign(Gtk.Align.CENTER)
            image.set_valign(Gtk.Align.CENTER)
        self.set_child(self._normal)
        self.add_overlay(self._festive)
        self.set_festive(festive)

    def set_festive(self, on: bool) -> None:
        self._normal.set_visible(not on)
        self._festive.set_visible(bool(on))


def scrolled(child: Gtk.Widget, h: bool = False, v: bool = True) -> Gtk.ScrolledWindow:
    sw = Gtk.ScrolledWindow()
    sw.set_policy(Gtk.PolicyType.AUTOMATIC if h else Gtk.PolicyType.NEVER,
                  Gtk.PolicyType.AUTOMATIC if v else Gtk.PolicyType.NEVER)
    sw.set_child(child)
    return sw


def text_view(css_class: str, wrap: bool = False, editable: bool = False) -> Gtk.TextView:
    tv = Gtk.TextView()
    # Read-only by default: this is the log and console viewer. A field people type into says so.
    tv.set_editable(editable)
    tv.set_cursor_visible(editable)
    if editable:
        # Tab should leave the box, not type a tab into it.
        tv.set_accepts_tab(False)
    tv.set_monospace(True)
    tv.add_css_class(css_class)
    tv.set_wrap_mode(Gtk.WrapMode.WORD_CHAR if wrap else Gtk.WrapMode.NONE)
    tv.set_left_margin(8)
    tv.set_right_margin(8)
    tv.set_top_margin(6)
    tv.set_bottom_margin(6)
    return tv


def segmented(options: Iterable[str], active: int, on_change: Callable[[int], None]) -> Gtk.Box:
    """A row of linked toggle buttons, like the WPF Segment radio buttons."""
    row = Gtk.Box(spacing=2)
    row.add_css_class("segmented")
    row.set_halign(Gtk.Align.START)
    group = None
    for i, text in enumerate(options):
        tb = Gtk.ToggleButton(label=text)
        tb.set_cursor(Gdk.Cursor.new_from_name("pointer"))
        if group is not None:
            tb.set_group(group)
        else:
            group = tb
        tb.set_active(i == active)
        tb.connect("toggled", lambda b, idx=i: b.get_active() and on_change(idx))
        row.append(tb)
    return row


def check(text: str, active: bool, on_toggle: Optional[Callable[[bool], None]] = None) -> Gtk.CheckButton:
    cb = Gtk.CheckButton(label=text)
    cb.set_active(active)
    cb.set_cursor(Gdk.Cursor.new_from_name("pointer"))
    if on_toggle is not None:
        cb.connect("toggled", lambda b: on_toggle(b.get_active()))
    return cb


# ------------------------------------------------------------------------------- windows

def fit_to_screen(win: Gtk.Window, width: int, height: int) -> None:
    """Open no larger than the monitor: a 1366x768 laptop at 125% cannot show a 780 px dialog."""
    try:
        display = Gdk.Display.get_default()
        monitors = display.get_monitors() if display is not None else None
        if monitors is not None and monitors.get_n_items() > 0:
            geometry = monitors.get_item(0).get_geometry()
            width = min(width, max(420, geometry.width - 80))
            height = min(height, max(360, geometry.height - 140))
    except Exception:  # noqa: BLE001 - a missing display must not stop the window opening
        pass
    win.set_default_size(width, height)


def style_window(win: Gtk.Window) -> None:
    win.add_css_class("vl")
    try:
        # X11/compositors that still read the window's icon name get the app icon too; Wayland
        # matches the application id to the installed $APP_ID.desktop entry and its icon.
        if hasattr(win, "set_icon_name"):
            win.set_icon_name(APP_ID)
    except Exception:  # noqa: BLE001 - an icon name must never stop a window opening
        pass
    if theme.deck_on():
        win.add_css_class("deck")


def copy_text(widget: Gtk.Widget, text: str) -> bool:
    try:
        data = GLib.Bytes.new(text.encode("utf-8"))
        provider = Gdk.ContentProvider.new_union([
            Gdk.ContentProvider.new_for_bytes("text/plain;charset=utf-8", data),
            Gdk.ContentProvider.new_for_bytes("text/plain", data),
        ])
        widget.get_clipboard().set_content(provider)
        return True
    except Exception:  # noqa: BLE001
        return False


def open_uri(parent: Optional[Gtk.Window], uri: str) -> None:
    """Opens a URL in the browser or a folder in the file manager."""
    if uri.startswith("/") or os.path.isabs(uri):
        try:
            os.makedirs(uri, exist_ok=True) if not os.path.exists(uri) else None
        except OSError:
            pass
        launcher = Gtk.FileLauncher.new(Gio.File.new_for_path(uri))

        def done(src, res):
            try:
                src.launch_finish(res)
            except GLib.Error:
                notifier.open_uri(uri)
        launcher.launch(parent, None, done)
        return
    launcher = Gtk.UriLauncher.new(uri)

    def done2(src, res):
        try:
            src.launch_finish(res)
        except GLib.Error:
            notifier.open_uri(uri)
    launcher.launch(parent, None, done2)


def _present_dialog(win: Gtk.Window, parent: Optional[Gtk.Window]) -> None:
    """Present a modal child only once its parent is on screen (Wayland otherwise can bury it)."""
    if parent is not None and not parent.get_mapped():
        shown = {"done": False}

        def show(*_args):
            if shown["done"]:
                return False
            shown["done"] = True
            win.present()
            return False

        parent.connect("map", show)
        return
    win.present()


def confirm(parent: Gtk.Window, message: str, detail: str, ok: str, on_answer: Callable[[bool], None]) -> None:
    """A window of our own, not Gtk.AlertDialog: the pad can reach its buttons and B cancels."""
    app = parent.get_application() if parent is not None else None
    win = Gtk.Window(application=app, title=message)
    if parent is not None:
        win.set_transient_for(parent)
    win.set_modal(True)
    style_window(win)
    fit_to_screen(win, 520, 260)

    answered = False

    def answer(value: bool) -> None:
        nonlocal answered
        if answered:
            return
        answered = True
        win.close()
        on_answer(value)

    root = margins(box(True, 12), 22, 24, 20, 24)
    win.set_child(root)
    root.append(label(message, "h1", wrap=True))
    if detail:
        root.append(label(detail, "meta", wrap=True))
    row = box(False, 8)
    row.set_halign(Gtk.Align.END)
    row.append(button("Cancel", "ghost", lambda: answer(False)))
    okay = button(ok, "primary", lambda: answer(True))
    row.append(okay)
    root.append(row)

    def closed(*_args):
        nonlocal answered
        if answered:
            return False
        # Closing the prompt with its window X is a No: let GTK finish closing it instead of
        # calling win.close() recursively here, which GTK ignores and leaves the prompt stuck.
        answered = True
        on_answer(False)
        return False

    win.connect("close-request", closed)
    _present_dialog(win, parent)
    okay.grab_focus()


def inform(parent: Optional[Gtk.Window], message: str, detail: str = "") -> None:
    app = parent.get_application() if parent is not None else None
    win = Gtk.Window(application=app, title=message)
    if parent is not None:
        win.set_transient_for(parent)
    win.set_modal(True)
    style_window(win)
    fit_to_screen(win, 520, 240)

    root = margins(box(True, 12), 22, 24, 20, 24)
    win.set_child(root)
    root.append(label(message, "h1", wrap=True))
    if detail:
        root.append(label(detail, "meta", wrap=True))
    row = box(False, 8)
    row.set_halign(Gtk.Align.END)
    okay = button("OK", "primary", lambda: win.close())
    row.append(okay)
    root.append(row)
    win.connect("close-request", lambda *_: False)
    _present_dialog(win, parent)
    okay.grab_focus()


def pick_folder(parent: Gtk.Window, title: str, current: Optional[str], on_pick: Callable[[str], None]) -> None:
    dlg = Gtk.FileDialog()
    dlg.set_title(title)
    dlg.set_modal(True)
    if current and os.path.isdir(current):
        dlg.set_initial_folder(Gio.File.new_for_path(current))

    def done(src, res):
        try:
            f = src.select_folder_finish(res)
        except GLib.Error:
            return
        if f is not None and f.get_path():
            on_pick(f.get_path())
    dlg.select_folder(parent, None, done)
