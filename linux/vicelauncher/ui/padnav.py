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


def _dropdown_step(focus: Optional[Gtk.Widget], action: str) -> bool:
    """Left and right change a dropdown's value, so the pad can always pick one."""
    if not isinstance(focus, Gtk.DropDown) or action not in ("left", "right"):
        return False
    model = focus.get_model()
    count = model.get_n_items() if model is not None else 0
    if count <= 0:
        return False
    step = -1 if action == "left" else 1
    focus.set_selected((focus.get_selected() + step) % count)
    return True


def _move(window: Gtk.Window, action: str) -> bool:
    focus = window.get_focus()
    if _dropdown_step(focus, action):
        return True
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
    return False


def _activate(window: Gtk.Window) -> bool:
    focus = window.get_focus()
    row = row_of(focus)
    if row is not None:
        row.activate()
        return True
    if focus is None:
        return bool(window.child_focus(Gtk.DirectionType.TAB_FORWARD))
    if isinstance(focus, Gtk.DropDown):
        model = focus.get_model()
        count = model.get_n_items() if model is not None else 0
        if count > 0:
            focus.set_selected((focus.get_selected() + 1) % count)
            return True
        return False
    if isinstance(focus, Gtk.CheckButton):
        # A radio is chosen, never turned off; a checkbox toggles.
        radio = getattr(Gtk, "RadioButton", None)
        focus.set_active(True if radio is not None and isinstance(focus, radio)
                         else not focus.get_active())
        return True
    if isinstance(focus, Gtk.ToggleButton):
        # GTK4 groups the settings rail as ToggleButtons: choosing one must not uncheck it.
        group = focus.get_group() if hasattr(focus, "get_group") else None
        focus.set_active(True if group is not None else not focus.get_active())
        return True
    if isinstance(focus, Gtk.Switch):
        focus.set_active(not focus.get_active())
        return True
    try:
        focus.activate()
        return True
    except (AttributeError, TypeError):
        return False


def _scroller(widget: Optional[Gtk.Widget]) -> Optional[Gtk.ScrolledWindow]:
    while widget is not None:
        if isinstance(widget, Gtk.ScrolledWindow):
            return widget
        widget = widget.get_parent()
    return None


def _first_scroller(widget: Optional[Gtk.Widget]) -> Optional[Gtk.ScrolledWindow]:
    if widget is None:
        return None
    if isinstance(widget, Gtk.ScrolledWindow):
        return widget
    child = widget.get_first_child()
    while child is not None:
        found = _first_scroller(child)
        if found is not None:
            return found
        child = child.get_next_sibling()
    return None


def _scroll(window: Gtk.Window, direction: str) -> bool:
    target = _scroller(window.get_focus()) or _first_scroller(window.get_child())
    if target is None:
        return False
    adjustment = target.get_vadjustment()
    if adjustment is None:
        return False
    span = 96
    value = adjustment.get_value() + (-span if direction == "scroll-up" else span)
    top = adjustment.get_lower()
    bottom = max(top, adjustment.get_upper() - adjustment.get_page_size())
    adjustment.set_value(max(top, min(bottom, value)))
    return True


def navigate(window: Gtk.Window, action: str) -> bool:
    """One controller action on the active window; True when it was used."""
    if window is None:
        return False
    if action in DIRECTIONS:
        if _move(window, action):
            return True
        # Nothing focusable in that direction: the stick scrolls the page under the ring.
        if action in ("up", "down"):
            return _scroll(window, "scroll-up" if action == "up" else "scroll-down")
        return False
    if action in ("scroll-up", "scroll-down"):
        return _scroll(window, action)
    if action in ("a", "x"):
        return _activate(window)
    if action == "y":
        return bool(window.child_focus(Gtk.DirectionType.TAB_FORWARD))
    if action == "b":
        back = getattr(window, "pad_back", None)
        if callable(back):
            back()
            return True
        if getattr(window, "pad_close_guard", False):
            return True
        window.close()
        return True
    return False
