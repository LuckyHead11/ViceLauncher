"""Pad navigation: moves the focus or the selected row the way a d-pad does on a console.

The active window is used, so the same actions work in dialogs, the save manager and the main
window. A list keeps its own selection; everywhere else the focus moves to the next widget.
"""

from __future__ import annotations

from typing import Optional

from gi.repository import Gtk

DIRECTIONS = {
    "up": Gtk.DirectionType.UP,
    "down": Gtk.DirectionType.DOWN,
    "left": Gtk.DirectionType.LEFT,
    "right": Gtk.DirectionType.RIGHT,
}


def row_of(widget: Optional[Gtk.Widget]) -> Optional[Gtk.ListBoxRow]:
    while widget is not None and not isinstance(widget, Gtk.ListBoxRow):
        widget = widget.get_parent()
    return widget


def _move(window: Gtk.Window, action: str) -> bool:
    focus = window.get_focus()
    row = row_of(focus)
    if row is not None and action in ("up", "down"):
        box = row.get_parent()
        if isinstance(box, Gtk.ListBox):
            index = row.get_index() + (-1 if action == "up" else 1)
            target = box.get_row_at_index(index)
            if target is not None:
                box.select_row(target)
                target.grab_focus()
                return True
    if focus is not None:
        try:
            if focus.child_focus(DIRECTIONS[action]):
                return True
        except (TypeError, AttributeError):
            pass
    try:
        if window.child_focus(DIRECTIONS[action]):
            return True
    except (TypeError, AttributeError):
        pass
    return bool(window.child_focus(Gtk.DirectionType.TAB_FORWARD))


def _activate(window: Gtk.Window) -> bool:
    focus = window.get_focus()
    row = row_of(focus)
    if row is not None:
        row.activate()
        return True
    if focus is None:
        return bool(window.child_focus(Gtk.DirectionType.TAB_FORWARD))
    try:
        focus.activate()
        return True
    except (AttributeError, TypeError):
        return False


def navigate(window: Gtk.Window, action: str) -> bool:
    """One controller action on the active window; True when it was used."""
    if window is None:
        return False
    if action in DIRECTIONS:
        return _move(window, action)
    if action in ("a", "x"):
        return _activate(window)
    if action == "y":
        return bool(window.child_focus(Gtk.DirectionType.TAB_FORWARD))
    if action == "b":
        window.close()
        return True
    return False
